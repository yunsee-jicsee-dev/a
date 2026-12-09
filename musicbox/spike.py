#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""경계곡 뮤직박스 — 맛보기 한 곡 「신호 대기 / 信号待機」

실행:   python3 spike.py            (Python 3.8 이상 + numpy)
종료:   q 또는 Ctrl+C

노래는 일본어이고, 처음부터 끝까지 UTAU 기본 음원 '데포코'가 부릅니다.
화면 가사는 기본이 한국어 번역입니다.

데포코 음원(Defoko 폴더나 Defoko.zip)은 이 파일과 같은 폴더, 지금 폴더,
홈 폴더 순서로 찾습니다. 다른 곳에 있으면 --voice 로 알려 주세요.
음원을 못 찾으면 대신 간단한 합성 목소리로 부릅니다.
(데포코 음원 자체는 재배포가 제한되어 있어 저장소에 넣지 않습니다.)

옵션:
  --lang ko|ja     화면 가사: ko = 한국어 번역(기본), ja = 일본어 원문
  --voice 경로     데포코 음원 폴더 또는 zip 파일
  --wav 파일.wav   소리만 WAV 파일로 저장하고 끝냅니다
  --mute           소리 없이 화면만 봅니다
  --offset 120     소리와 화면이 어긋나면 화면을 120ms 늦춥니다 (음수면 당김)
  --256            24비트 색이 안 나오는 터미널용 (예: 옛 macOS 터미널)

터미널 창은 80x24 칸 이상이어야 합니다. 윈도우는 'Windows 터미널'에서 실행하세요.
곡, 가사, 그림은 모두 이 파일을 위해 새로 만든 오마주입니다.
(이 파일은 느낌을 보기 위한 맛보기라서, 정식 버전에서는 구조가 달라질 수 있습니다.)
"""
import argparse
import functools
import os
import random
import shutil
import subprocess
import sys
import tempfile
import struct
import time
import unicodedata
import wave
import zipfile

try:
    import numpy as np
except ImportError:  # pragma: no cover
    sys.exit("numpy가 필요합니다.  pip install numpy  로 설치한 뒤 다시 실행하세요.")

SR = 44100
RNG = np.random.default_rng(20261130)

# ───────────────────────────── 곡 데이터 ─────────────────────────────
# 마디마다 코드 하나. 가사 한 줄 = 2마디(16분음표 32개), 음표 하나 = 가나 한 박(모라).
SONG = {
    "title": {"ko": "신호 대기", "ja": "信号待機"},
    "bpm": 132,
    "accent": (90, 240, 160),
    "vocal_transpose": -12,  # 데포코가 자연스럽게 부르는 음역으로 한 옥타브 내림
    "defoko_from": "intro",  # 이 구간부터 데포코가 부름 (첫 구간 = 처음부터 끝까지 데포코)
    "form": [
        ("intro", ["Am", "F", "G", "Am"]),
        ("verse", ["F", "G", "Em", "Am", "F", "G", "Am", "Am"]),
        ("pre", ["Dm", "Em", "F", "G"]),
        ("break", ["G"]),
        ("chorus", ["F", "G", "Am", "Bb", "F", "G", "Am", "Am"]),
        ("outro", ["F", "G", "Am", "Am"]),
    ],
    # (구간, 구간 안의 마디 위치, 부르는 가나(박마다 띄어 씀), 멜로디 "음:16분음표길이" (r = 쉼표),
    #  일본어 가사, 한국어 번역)
    "lines": [
        ("verse", 0, "き れ た で ん わ が な る",
         "r:2 E5:2 E5:2 D5:2 C5:2 C5:2 D5:2 E5:2 G5:4 E5:8",
         "切れた電話が鳴る", "끊긴 전화가 울려요"),
        ("verse", 2, "で て も だ れ も い な い",
         "r:2 D5:2 D5:2 C5:2 B4:2 C5:2 D5:2 E5:4 D5:2 A4:8",
         "出ても誰もいない", "받아도 아무도 없죠"),
        ("verse", 4, "じゅ わ き の む こ う わ う み",
         "r:2 E5:2 E5:2 G5:2 A5:2 G5:2 E5:2 D5:2 E5:2 C5:2 C5:8",
         "受話器の向こうは海", "수화기 너머는 바다"),
        ("verse", 6, "だ れ か が な ま え を か ぞ え る",
         "C5:2 D5:2 E5:2 E5:2 D5:2 C5:2 B4:2 C5:2 C5:2 D5:2 C5:2 A4:8",
         "誰かが名前を数える", "누군가 이름을 세고 있어요"),
        ("pre", 0, "ぴ と い う お と の あ と に",
         "A5:8 G5:2 E5:2 D5:2 E5:2 E5:2 D5:2 E5:2 G5:2 E5:6",
         "ピーという音の後に", "삐 소리가 난 뒤에"),
        ("pre", 2, "お は な し く だ さ い",
         "r:4 D5:2 D5:2 E5:2 G5:2 A5:2 G5:2 A5:4 G5:12",
         "お話しください", "말씀하세요"),
        ("chorus", 0, "こ こ わ ま だ し ん ご た い き",
         "A5:2 A5:2 G5:2 E5:2 G5:2 A5:2 A5:2 G5:4 E5:2 E5:2 E5:6",
         "ここはまだ信号待機", "여기는 아직 신호 대기"),
        ("chorus", 2, "だ れ も わ た し を さ が さ な い",
         "E5:2 G5:2 A5:2 A5:2 A5:2 G5:2 F5:2 F5:2 E5:2 E5:2 D5:2 D5:6",
         "誰も私を探さない", "아무도 날 찾지 않아요"),
        ("chorus", 4, "お な じ ば ん ご を お し て",
         "A5:2 A5:2 G5:2 E5:2 G5:2 A5:4 G5:2 E5:2 D5:2 E5:6",
         "同じ番号を押して", "같은 번호를 누르고"),
        ("chorus", 6, "お な じ こ え で こ た え る",
         "A5:2 A5:2 G5:2 E5:2 D5:2 C5:2 D5:4 C5:2 C5:2 A4:10",
         "同じ声で答える", "같은 목소리로 대답해"),
        ("outro", 0, "せ つ ぞ く を しゅ りょ し ま し た",
         "r:4 E5:2 E5:2 E5:2 E5:2 E5:2 E5:4 E5:4 D5:2 C5:2 C5:2 A4:16",
         "接続を終了しました", "연결을 종료했습니다"),
    ],
}

# 코드: (베이스 음, 패드 화음)
CHORDS = {
    "F": (41, (53, 57, 60, 64)),
    "G": (43, (55, 59, 62, 67)),
    "Em": (40, (52, 55, 59, 62)),
    "Am": (45, (57, 60, 64, 67)),
    "Dm": (38, (50, 53, 57, 60)),
    "Bb": (46, (58, 62, 65, 69)),
}
ARP = (0, 1, 2, 3, 1, 2, 3, 2)  # 오르골 아르페지오 순서

_NN = {"C": 0, "C#": 1, "Db": 1, "D": 2, "D#": 3, "Eb": 3, "E": 4, "F": 5, "F#": 6,
       "Gb": 6, "G": 7, "G#": 8, "Ab": 8, "A": 9, "A#": 10, "Bb": 10, "B": 11}


def note(s):
    return 12 * (int(s[-1]) + 1) + _NN[s[:-1]]


def hz(m):
    return 440.0 * 2.0 ** ((m - 69) / 12.0)


_KANA = dict(p.split(":") for p in (
    "あ:a い:i う:u え:e お:o か:ka き:ki く:ku け:ke こ:ko さ:sa し:shi す:su せ:se そ:so "
    "た:ta ち:chi つ:tsu て:te と:to な:na に:ni ぬ:nu ね:ne の:no は:ha ひ:hi ふ:fu へ:he ほ:ho "
    "ま:ma み:mi む:mu め:me も:mo や:ya ゆ:yu よ:yo ら:ra り:ri る:ru れ:re ろ:ro わ:wa を:o ん:n "
    "が:ga ぎ:gi ぐ:gu げ:ge ご:go ざ:za じ:ji ず:zu ぜ:ze ぞ:zo だ:da ぢ:ji づ:zu で:de ど:do "
    "ば:ba び:bi ぶ:bu べ:be ぼ:bo ぱ:pa ぴ:pi ぷ:pu ぺ:pe ぽ:po").split())


def romaji(k):
    """가나 한 박 → 로마자 (예: き→ki, しゅ→shu, ん→n)."""
    if len(k) == 2 and k[1] in "ゃゅょ":
        base = _KANA[k[0]]
        base = base[:-1] if base.endswith("i") else base
        if base in ("sh", "ch", "j"):
            return base + "auo"["ゃゅょ".index(k[1])]
        return base + "y" + "auo"["ゃゅょ".index(k[1])]
    return _KANA[k]


class Timeline:
    def __init__(self, song):
        self.beat = 60.0 / song["bpm"]
        self.bar = 4 * self.beat
        self.s16 = self.beat / 4
        self.sections = []
        t = 0.0
        for name, chords in song["form"]:
            self.sections.append({"name": name, "t0": t, "t1": t + len(chords) * self.bar, "chords": chords})
            t += len(chords) * self.bar
        self.length = t
        self.lines = []
        order = [s["name"] for s in self.sections]
        defoko_from = order.index(song.get("defoko_from", order[-1]))
        tr = self.transpose = song.get("vocal_transpose", 0)
        for sec_name, bar_off, kana, mel, ja, ko in song["lines"]:
            t0 = self.section(sec_name)["t0"] + bar_off * self.bar
            morae = kana.split()
            notes, pos = [], 0.0
            for tok in mel.split():
                name, d = tok.split(":")
                if name != "r":
                    notes.append((t0 + pos * self.s16, float(d) * self.s16, note(name) + tr))
                pos += float(d)
            if len(notes) != len(morae):
                raise ValueError(f"가나 수({len(morae)})와 음표 수({len(notes)})가 다릅니다: {ja}")
            for k in morae:
                romaji(k)  # 모르는 가나면 여기서 바로 KeyError
            syls = [{"ch": k, "t": a, "dur": b, "m": m} for k, (a, b, m) in zip(morae, notes)]
            self.lines.append({"text": {"ja": ja, "ko": ko}, "sec": sec_name, "t0": syls[0]["t"],
                               "end": syls[-1]["t"] + syls[-1]["dur"], "syls": syls,
                               "defoko": order.index(sec_name) >= defoko_from})

    def section(self, name):
        return next(s for s in self.sections if s["name"] == name)

    def section_at(self, t):
        for s in self.sections:
            if t < s["t1"]:
                return s
        return self.sections[-1]


# ───────────────────────────── 소리 합성 ─────────────────────────────
def fade(x, a=0.003, r=0.01):
    n = len(x)
    a, r = min(int(a * SR), n // 2), min(int(r * SR), n // 2)
    if a:
        x[:a] *= np.linspace(0, 1, a)
    if r:
        x[-r:] *= np.linspace(1, 0, r)
    return x


def _gain(f, lo, hi, order):
    g = np.ones_like(f)
    if hi:
        g /= np.sqrt(1 + (f / hi) ** (2 * order))
    if lo:
        g /= np.sqrt(1 + (lo / np.maximum(f, 1e-3)) ** (2 * order))
    return g


@functools.lru_cache(maxsize=None)
def _fir(lo, hi, order, taps=4097):
    """ffilt와 같은 모양의 필터를 짧은 FIR(대칭, 가운데 정렬)로 만든다."""
    nf = 16384
    h = np.fft.irfft(_gain(np.fft.rfftfreq(nf, 1.0 / SR), lo, hi, order), nf)
    return (np.roll(h, taps // 2)[:taps] * np.hanning(taps)).astype(np.float32)


def blockconv(x, h, block=1 << 16):
    """긴 소리 x에 h를 블록 단위로 합성곱 (메모리를 조금만 씀). 길이 len(x)+len(h)-1, float32."""
    L = len(h)
    nf = 1 << (block + L - 2).bit_length()
    H = np.fft.rfft(h, nf)
    y = np.zeros(len(x) + L - 1, np.float32)
    for i in range(0, len(x), block):
        seg = x[i:i + block]
        out = np.fft.irfft(np.fft.rfft(seg, nf) * H, nf)[: len(seg) + L - 1]
        y[i:i + len(out)] += out
    return y


def ffilt(x, lo=None, hi=None, order=2):
    """간단한 필터 (lo 아래 / hi 위를 깎음). 짧은 소리는 FFT 한 번, 긴 소리는 블록 단위."""
    n = len(x)
    if n <= 1 << 16:
        return np.fft.irfft(np.fft.rfft(x) * _gain(np.fft.rfftfreq(n, 1.0 / SR), lo, hi, order), n)
    h = _fir(lo, hi, order)
    return blockconv(x, h)[len(h) // 2: len(h) // 2 + n]


def fftconv(x, h):
    return blockconv(x, h)[: len(x)]


def reverb(x, decay):
    n = int(decay * SR)
    t = np.arange(n) / SR
    h = RNG.standard_normal(n) * np.exp(-t * 6.9 / decay)
    h = ffilt(h, hi=4000)
    h[: int(0.015 * SR)] = 0
    return fftconv(x, h / np.sqrt((h ** 2).sum()))


def echo(x, d, taps=3):
    y = np.zeros_like(x)
    k = int(d * SR)
    for i in range(1, taps + 1):
        y[i * k:] += 0.3 * 0.4 ** (i - 1) * x[: len(x) - i * k]
    return ffilt(y, lo=300, hi=3500)


@functools.lru_cache(maxsize=None)
def kick():
    n = int(0.42 * SR)
    t = np.arange(n) / SR
    ph = 2 * np.pi * np.cumsum(46 + 130 * np.exp(-t * 30)) / SR
    s = np.sin(ph) * np.exp(-t * 6.0) + 0.25 * RNG.standard_normal(n) * np.exp(-t * 400)
    return np.tanh(1.6 * s)


@functools.lru_cache(maxsize=None)
def clap():
    n = int(0.3 * SR)
    t = np.arange(n) / SR
    e = np.zeros(n)
    for d in (0.0, 0.009, 0.018):
        m = t >= d
        e[m] += np.exp(-(t[m] - d) * 160)
    e += 0.5 * np.exp(-t * 16) * (t >= 0.02)
    return ffilt(RNG.standard_normal(n) * e, lo=900, hi=3500) * 0.8


@functools.lru_cache(maxsize=None)
def hat(decay):
    n = int(0.25 * SR)
    t = np.arange(n) / SR
    return ffilt(RNG.standard_normal(n), lo=5500) * np.exp(-t * decay) * 0.9


@functools.lru_cache(maxsize=None)
def crash(dur=1.8):
    n = int(dur * SR)
    t = np.arange(n) / SR
    return ffilt(RNG.standard_normal(n), lo=2500) * np.exp(-t * 2.2) * 0.25


@functools.lru_cache(maxsize=None)
def bass(m, dur, bright=0.6, decay=2.0):
    n = int(dur * SR)
    t = np.arange(n) / SR
    f = hz(m)
    ph = 2 * np.pi * f * t
    cut = 160 + 1400 * bright * np.exp(-t * 16)
    s = 0.7 * np.sin(ph)
    for k in range(1, 14):
        if k * f > 5000:
            break
        s += np.sin(k * ph) / k / np.sqrt(1 + (k * f / cut) ** 4)
    return fade(s * np.exp(-t * decay), 0.002, 0.02) * 0.5


@functools.lru_cache(maxsize=None)
def pad(notes, dur, bright):
    n = int((dur + 0.45) * SR)
    t = np.arange(n) / SR
    s = np.zeros(n)
    cut = 900 + 1800 * bright
    for m in notes:
        for det in (-0.09, 0.09):
            f = hz(m + det)
            ph = 2 * np.pi * f * t + RNG.uniform(0, 6.28)
            for k in range(1, 7):
                if k * f > 6000:
                    break
                s += np.sin(k * ph) / k / np.sqrt(1 + (k * f / cut) ** 4)
    env = np.minimum(1, t / 0.22) * np.where(t < dur, 1.0, np.exp(-(t - dur) * 9))
    return s * env * 0.09


@functools.lru_cache(maxsize=None)
def bell(m, dur=0.9):
    """오르골 같은 맑은 종소리."""
    n = int(dur * SR)
    t = np.arange(n) / SR
    f = hz(m)
    s = (np.sin(2 * np.pi * f * t) * np.exp(-t * 4.5)
         + 0.3 * np.sin(2 * np.pi * f * 3.01 * t) * np.exp(-t * 10)
         + 0.1 * np.sin(2 * np.pi * f * 5.43 * t) * np.exp(-t * 18))
    return fade(s, 0.001, 0.05) * 0.22


def beep(f, dur):
    """전화 "삐—": 패미컴 펄스파(50%)로, 음량 일정."""
    n = int(dur * SR)
    return fade(pulse_wave(np.full(n, nes_hz(f)), 0.5), 0.004, 0.01) * 0.3


# ── 패미컴(NES) 소리: 펄스파·32단계 삼각파·15비트 노이즈 ──
NES_CPU = 1789773.0
NES_NOISE = (4, 8, 16, 32, 64, 96, 128, 160, 202, 254, 380, 508, 762, 1016, 2034, 4068)
TRI32 = np.concatenate([np.arange(15, -1, -1), np.arange(0, 16)]) / 7.5 - 1.0


def nes_hz(f, div=16):
    """NES는 음높이를 정수 주기로 정해서 높은 음일수록 살짝 어긋난다. 그 어긋남까지 흉내낸다."""
    return NES_CPU / (div * max(1, round(NES_CPU / (div * f))))


def nes_env(n, decay, vol):
    """16단계 음량을 1/60초마다 decay씩 줄인다."""
    return np.maximum(0.0, np.floor(vol - (np.arange(n) * 60 // SR) * decay)) / 15.0


def _blep(p, dt):
    y = np.zeros_like(p)
    m = p < dt
    x = p[m] / dt[m]
    y[m] = 2 * x - x * x - 1
    m = p > 1 - dt
    x = (p[m] - 1) / dt[m]
    y[m] = x * x + 2 * x + 1
    return y


def pulse_wave(freqs, duty):
    """샘플마다 주파수가 주어진 펄스파 (모서리를 살짝 다듬어 귀 아픈 잡음을 줄임)."""
    dt = freqs / SR
    p = np.cumsum(dt) % 1.0
    return np.where(p < duty, 1.0, -1.0) + _blep(p, dt) - _blep((p - duty) % 1.0, dt)


@functools.lru_cache(maxsize=None)
def nes_pulse(m, dur, duty=0.25, decay=0.6, vol=12):
    n = int(dur * SR)
    return fade(pulse_wave(np.full(n, nes_hz(hz(m))), duty) * nes_env(n, decay, vol), 0.001, 0.004) * 0.5


@functools.lru_cache(maxsize=None)
def nes_arp(notes, dur, duty=0.125, decay=0.5, vol=10):
    """1/60초마다 화음 음을 돌아가며 바꾸는 패미컴식 아르페지오 (한 음으로 화음 흉내)."""
    n = int(dur * SR)
    fs = np.array([nes_hz(hz(m)) for m in notes])
    f = fs[(np.arange(n) * 60 // SR) % len(notes)]
    return fade(pulse_wave(f, duty) * nes_env(n, decay, vol), 0.001, 0.004) * 0.5


@functools.lru_cache(maxsize=None)
def nes_tri(m, dur):
    """32단계 계단 삼각파 (패미컴 베이스 소리). 음량 조절이 없는 것까지 원래대로."""
    n = int(dur * SR)
    idx = (np.arange(n) * nes_hz(hz(m), 32) * 32 / SR).astype(np.int64) % 32
    return fade(TRI32[idx].astype(np.float64), 0.001, 0.008) * 0.5


@functools.lru_cache(maxsize=None)
def _lfsr(short):
    r, out = 1, []
    for _ in range(93 if short else 32767):
        b = (r ^ (r >> (6 if short else 1))) & 1
        r = (r >> 1) | (b << 14)
        out.append(1.0 if r & 1 else -1.0)
    return np.array(out)


@functools.lru_cache(maxsize=None)
def nes_noise(period, dur, short=False, decay=3, vol=10):
    """15비트 노이즈. short=True면 쇳소리 나는 짧은 반복 모드."""
    n = int(dur * SR)
    seq = _lfsr(short)
    idx = (np.arange(n) * (NES_CPU / NES_NOISE[period]) / SR).astype(np.int64) % len(seq)
    return seq[idx] * nes_env(n, decay, vol) * 0.4


def riser(dur):
    n = int(dur * SR)
    x = RNG.standard_normal(n)
    out = np.zeros(n)
    for i in range(0, n, 2048):
        out[i:i + 2048] = ffilt(x[i:i + 2048], lo=200, hi=300 + 6000 * (i / n) ** 2)
    return out * np.linspace(0, 1, n) ** 2 * 0.15


# 보컬: 글자의 모음에 맞춰 "아/에/이/오/우" 소리를 내는 합성 목소리
VF = {  # 포먼트 주파수, 세기
    "a": ((830, 1300, 2900), (1.0, 0.7, 0.25)),
    "e": ((520, 1950, 2850), (1.0, 0.55, 0.3)),
    "i": ((320, 2500, 3300), (1.0, 0.4, 0.3)),
    "o": ((520, 880, 2800), (1.0, 0.6, 0.15)),
    "u": ((350, 850, 2700), (1.0, 0.4, 0.12)),
    "eo": ((650, 1150, 2800), (1.0, 0.6, 0.2)),
    "eu": ((380, 1500, 2800), (1.0, 0.4, 0.2)),
    "n": ((260, 1700, 2700), (0.5, 0.12, 0.06)),
    "m": ((260, 1100, 2500), (0.5, 0.1, 0.05)),
    "ng": ((260, 1200, 2500), (0.5, 0.1, 0.05)),
    "l": ((380, 1300, 2700), (0.8, 0.3, 0.15)),
}
VOWEL = {"a": "a", "i": "i", "u": "eu", "e": "e", "o": "o", "n": "n"}  # 일본어 う는 입술을 안 내밈 → 'eu'
FRIC = {"s": ("s", 0.07), "sh": ("s", 0.08), "z": ("j", 0.04), "j": ("j", 0.045), "ch": ("j", 0.05),
        "ts": ("j", 0.05), "h": ("h", 0.05), "f": ("h", 0.05)}
PLOS = {"k": 0.025, "g": 0.012, "t": 0.02, "d": 0.012, "p": 0.025, "b": 0.012, "r": 0.006}
NASAL = {"n": "n", "m": "m"}


def kana_spec(k):
    """가나 한 박 → (자음 소리, 시작 모양, 모음)."""
    r = romaji(k)
    if r == "n":
        return None, None, "n"
    c, v = r[:-1], r[-1]
    glide = None
    if len(c) > 1 and c.endswith("y"):
        c, glide = c[:-1], "i"
    elif c == "y":
        c, glide = "", "i"
    elif c == "w":
        c, glide = "", "eu"
    if c in FRIC:
        burst = FRIC[c]
    elif c in PLOS:
        burst = ("p", PLOS[c])
    else:
        burst = None
    return burst, glide or NASAL.get(c) or ("l" if c == "r" else None), VOWEL[v]


def vocal(ch, m, dur, m_prev=None):
    """가나 한 박을 합성 목소리로 부른다. (소리, 자음이 박자보다 먼저 나오는 시간) 을 돌려준다."""
    burst, on, vowel = kana_spec(ch)
    pre = burst[1] if burst else 0.0
    n = int((pre + dur) * SR)
    tv = np.arange(n) / SR - pre
    v_end = dur
    start = m_prev if m_prev is not None else m - 0.8
    semi = m + (start - m) * np.exp(-np.clip(tv, 0, None) / 0.018)
    semi = semi + 0.32 * np.clip((tv - 0.2) / 0.25, 0, 1) * np.sin(2 * np.pi * 5.4 * tv)
    f0 = 440.0 * 2 ** ((semi - 69) / 12)
    ph = 2 * np.pi * np.cumsum(f0) / SR

    def fa(v):
        return np.array(VF[v][0], float)[:, None], np.array(VF[v][1], float)[:, None]

    F, A = fa(vowel)
    F, A = np.repeat(F, n, 1), np.repeat(A, n, 1)
    if on:
        w = np.clip(tv / 0.07, 0, 1)
        Fo, Ao = fa(on)
        F, A = Fo * (1 - w) + F * w, Ao * (1 - w) + A * w
    bw = np.maximum(np.array([110.0, 140.0, 260.0])[:, None], 0.5 * f0[None, :])
    A = A * np.array([1.0, 1.0, 1.8])[:, None] * (2.0 if vowel == "n" else 1.0)
    out = np.zeros(n)
    for k in range(1, max(1, int(6500 / (hz(m) * 1.03))) + 1):
        g = (A * np.exp(-0.5 * ((k * f0[None, :] - F) / bw) ** 2)).sum(0) + 0.012
        out += g * k ** -0.25 * np.sin(k * ph)
    amp = np.clip(tv / 0.02, 0, 1) * np.clip((v_end - tv) / 0.04, 0, 1)
    amp *= 1.0 - 0.18 * np.clip(tv / max(dur, 1e-3), 0, 1)
    out = out * amp + ffilt(RNG.standard_normal(n), lo=1500, hi=6000) * amp * 0.035
    if burst:
        kind, bl = burst
        nb = min(n, int((bl + 0.015) * SR))
        tb = np.arange(nb) / SR
        z = RNG.standard_normal(nb)
        hump = np.sin(np.pi * np.clip(tb / (bl + 0.015), 0, 1)) ** 0.7
        if kind == "s":
            out[:nb] += ffilt(z, lo=4500) * hump * 0.55
        elif kind == "j":
            out[:nb] += ffilt(z, lo=2200, hi=7000) * hump * 0.45
        elif kind == "h":
            out[:nb] += ffilt(z, lo=600, hi=3500) * hump * 0.25
        else:
            out[:nb] += ffilt(z, lo=500, hi=5000) * np.exp(-tb * 90) * 0.6
    return out * 0.22, pre


# ───────────── 데포코 (UTAU 음원): 음원 조각의 음높이·길이를 바꿔 이어 붙인다 ─────────────
class Voicebank:
    """UTAU 음원 폴더나 zip 파일을 읽는다. oto.ini 설정대로 소리 조각을 꺼내 쓴다."""

    def __init__(self, path):
        self.path, self.zip, self.names = path, None, None
        if os.path.isfile(path) and zipfile.is_zipfile(path):
            self.zip = zipfile.ZipFile(path)
            self.names = {}
            for info in self.zip.infolist():
                name = info.filename
                if not info.flag_bits & 0x800:  # 일본 윈도우에서 만든 zip은 파일 이름이 cp932
                    try:
                        name = name.encode("cp437").decode("cp932")
                    except UnicodeError:
                        pass
                self.names[name.replace("\\", "/").rsplit("/", 1)[-1]] = info
        elif os.path.isdir(path) and not os.path.exists(os.path.join(path, "oto.ini")):
            for sub in sorted(os.listdir(path)):  # Defoko/Defoko/oto.ini 처럼 한 겹 더 들어간 경우
                if os.path.exists(os.path.join(path, sub, "oto.ini")):
                    self.path = os.path.join(path, sub)
                    break
        self.oto = {}
        for line in self._read("oto.ini").decode("cp932", "replace").splitlines():
            if "=" not in line:
                continue
            fn, rest = line.split("=", 1)
            p = rest.split(",")
            if len(p) < 6:
                continue
            alias = p[0].strip() or fn.rsplit(".", 1)[0]
            if alias.startswith("*") or alias in self.oto:
                continue
            self.oto[alias] = (fn.strip(),) + tuple(float(v or 0) for v in p[1:6])
        self._cache = {}
        self.sample(self.oto["あ"][0])  # 소리 파일을 실제로 읽을 수 있는지 미리 확인

    def _read(self, name):
        if self.zip is not None:
            return self.zip.read(self.names[name])
        with open(os.path.join(self.path, name), "rb") as f:
            return f.read()

    def sample(self, fn):
        if fn in self._cache:
            return self._cache[fn]
        import io
        with wave.open(io.BytesIO(self._read(fn))) as w:
            sr, ch, raw = w.getframerate(), w.getnchannels(), w.readframes(w.getnframes())
        x = np.frombuffer(raw, "<i2").astype(np.float64) / 32768
        if ch > 1:
            x = x.reshape(-1, ch).mean(1)
        if sr != SR:
            x = np.interp(np.arange(int(len(x) * SR / sr)) * sr / SR, np.arange(len(x)), x)
        try:  # .frq: 256샘플마다 음높이 (55Hz = 무성음 표시)
            b = self._read(fn[:-4] + "_wav.frq")
            spf, nfr = struct.unpack_from("<i", b, 8)[0], struct.unpack_from("<i", b, 36)[0]
            fr = np.frombuffer(b, "<f8", count=2 * nfr, offset=40).reshape(nfr, 2)[:, 0]
            f0 = np.repeat(fr, int(round(spf * SR / sr)))
        except (KeyError, FileNotFoundError, struct.error, ValueError):
            f0 = np.full(len(x), 207.0)
        f0 = np.concatenate([f0, np.full(max(0, len(x) - len(f0)), f0[-1] if len(f0) else 0.0)])[: len(x)]
        self._cache[fn] = (x,) + epochs(x, f0)
        return self._cache[fn]


def epochs(x, f0):
    """유성음은 한 주기마다 파형 꼭대기에, 무성음은 4ms마다 기준점을 찍는다."""
    n = len(x)
    xl = ffilt(x, hi=1000)
    marks, per, voiced = [], [], []
    i = 0
    while i < n:
        if f0[i] > 60:
            P = SR / f0[i]
            if voiced and voiced[-1]:
                lo, hi = int(marks[-1] + 0.75 * P), int(marks[-1] + 1.25 * P) + 1
            else:
                lo, hi = i, int(i + P) + 1
            hi = min(hi, n)
            if hi <= lo:
                break
            j = lo + int(np.argmax(xl[lo:hi]))
            marks.append(j)
            per.append(P)
            voiced.append(True)
            i = j + 1
        else:
            marks.append(i)
            per.append(176.0)
            voiced.append(False)
            i += 176
    return np.array(marks), np.array(per), np.array(voiced)


_HANN = {}


def psola(x, marks, per, voiced, src, f0_out):
    """src[출력 샘플] = 원본에서 읽을 위치, f0_out[출력 샘플] = 목표 음높이(Hz)."""
    n_out = len(src)
    pad_ = int(per.max()) + 2
    xp = np.pad(x, (pad_, pad_))
    out = np.zeros(n_out + 2 * pad_)
    ws = np.zeros_like(out)
    t = 0.0
    while t < n_out:
        ti = int(t)
        k = int(np.searchsorted(marks, src[ti]))
        if k >= len(marks) or (k > 0 and src[ti] - marks[k - 1] < marks[k] - src[ti]):
            k -= 1
        L = int(per[k])
        w = _HANN.get(L)
        if w is None:
            w = _HANN[L] = np.hanning(2 * L + 1)
        m = marks[k] + pad_
        o = ti + pad_ - L
        out[o:o + 2 * L + 1] += xp[m - L:m + L + 1] * w
        ws[o:o + 2 * L + 1] += w
        t += SR / f0_out[ti] if voiced[k] else per[k]
    return out[pad_:pad_ + n_out] / np.maximum(ws[pad_:pad_ + n_out], 0.5)


def fit_pre(oto, prev_dur):
    """UTAU처럼: 앞 음표가 짧으면 자음이 앞 음표를 절반 넘게 잡아먹지 않도록 (선행발성, 겹침)을 줄인다.
    돌려주는 값: (선행발성 ms, 겹침 ms, 자음 앞부분을 건너뛸 ms)."""
    pre, ov = oto[4], max(0.0, oto[5])
    if prev_dur is not None and pre - ov > prev_dur * 500:
        k = prev_dur * 500 / (pre - ov)
        return pre * k, ov * k, pre * (1 - k)
    return pre, ov, 0.0


def defoko_note(vb, kana, m, dur, m_prev, fit, nxt_fit):
    """데포코로 가나 한 박을 부른다. fit = fit_pre() 결과, nxt_fit = 이어지는 다음 박의 fit (없으면 None).
    (소리, 박자보다 먼저 나오는 시간) 을 돌려준다."""
    fn, off, cons, cut = vb.oto[kana][:4]
    pre, ov, skip = fit
    x, marks, per, voiced = vb.sample(fn)
    ms = SR / 1000.0
    s0, sc = (off + skip) * ms, (off + cons) * ms
    s1 = len(x) - cut * ms if cut >= 0 else (off - cut) * ms
    s1 = max(s1, sc + 1)
    if nxt_fit is not None:  # 다음 박과 이어지면, 다음 박 자음과 겹치는 구간까지 소리를 끈다
        end = max(0.02, dur - (nxt_fit[0] - nxt_fit[1]) / 1000.0)
        tail = max(0.005, nxt_fit[1] / 1000.0)
    else:
        end, tail = dur + 0.04, 0.04
    n = max(1, int((pre / 1000.0 + end) * SR))
    tau = np.arange(n, dtype=np.float64)
    cl = sc - s0
    src = np.where(tau < cl, s0 + tau, sc + (tau - cl) * (s1 - sc) / max(1.0, n - cl))
    tv = tau / SR - pre / 1000.0
    start = m_prev if m_prev is not None else m - 0.8
    semi = m + (start - m) * np.exp(-np.clip(tv + 0.015, 0, None) / 0.025)
    semi = semi + 0.3 * np.clip((tv - 0.22) / 0.25, 0, 1) * np.sin(2 * np.pi * 5.6 * tv)
    y = psola(x, marks, per, voiced, np.clip(src, 0, len(x) - 1), 440.0 * 2 ** ((semi - 69) / 12))
    a = min(n, int(max(ov, 5) * ms))
    r = min(n, int(tail * SR))
    if a:
        y[:a] *= np.linspace(0, 1, a)
    if r:
        y[-r:] *= np.linspace(1, 0, r)
    return y, pre / 1000.0


def find_voice(arg=None):
    """데포코 음원을 찾아 읽는다. 없으면 None."""
    here = os.path.dirname(os.path.abspath(__file__))
    cands = [arg] if arg else []
    for d in (here, os.getcwd(), os.path.expanduser("~")):
        for name in ("Defoko", "Defoko.zip", os.path.join("voices", "Defoko"), os.path.join("voices", "Defoko.zip")):
            cands.append(os.path.join(d, name))
    for c in cands:
        if c and os.path.exists(c):
            try:
                return Voicebank(c)
            except Exception as e:  # 읽다가 실패하면 다음 후보로
                print("데포코 음원을 읽지 못했습니다 (%s): %s" % (c, e), flush=True)
                if os.path.isdir(c):
                    print("  압축을 풀 때 파일 이름이 깨졌을 수 있어요. zip 파일을 그대로 --voice 로 지정해 보세요.")
    return None


def place(buf, t, sig, gain=1.0):
    i = int(round(t * SR))
    if i < 0:
        sig, i = sig[-i:], 0
    j = min(len(buf), i + len(sig))
    if j > i:
        buf[i:j] += gain * sig[: j - i]


def sidechain(n, kicks, beat, depth=0.6):
    sc = np.ones(n, np.float32)
    L = int(beat * SR)
    e = 1 - depth * np.exp(-np.arange(L) / SR * 9)
    for kt in kicks:
        i = int(kt * SR)
        j = min(n, i + L)
        sc[i:j] = np.minimum(sc[i:j], e[: j - i])
    return sc


VOCAL_RMS = 0.158  # 데포코 보컬 음량 (소리가 나는 구간의 RMS)


def render(tl, vb=None):
    N = int((tl.length + 2.5) * SR)
    # 곡 길이만큼의 버퍼는 메모리를 많이 먹으니 float32로 (512MB 기기에서도 돌아가게)
    drums, bassb, padb, bellb, voc, fx, chip = (np.zeros(N, np.float32) for _ in range(7))
    beat, bar, s16 = tl.beat, tl.bar, tl.s16
    kicks = []
    for sec in tl.sections:
        name, nb = sec["name"], len(sec["chords"])
        for b, ch in enumerate(sec["chords"]):
            T = sec["t0"] + b * bar
            root, notes = CHORDS[ch]
            if name == "intro":
                place(padb, T, pad(notes, bar, 0.25), 0.9)
                for i in range(8):
                    place(bellb, T + i * beat / 2, bell(notes[ARP[i]] + 24), 0.9 if i % 2 == 0 else 0.6)
                if b >= 2:
                    for i in range(4):
                        place(drums, T + i * beat + beat / 2, hat(75), 0.5)
                if b == nb - 1:
                    place(fx, T, riser(bar), 1.0)
            elif name == "verse":
                for i in range(4):
                    place(drums, T + i * beat, kick(), 0.95)
                    kicks.append(T + i * beat)
                    place(drums, T + i * beat + beat / 2, hat(75), 0.9)
                    place(bassb, T + i * beat + beat / 2, bass(root, beat / 2 * 0.95), 1.0)
                    place(chip, T + i * beat + beat / 2, nes_tri(root + 12, beat / 2 * 0.9), 0.7)  # 삼각파 베이스
                place(padb, T, pad(notes, bar, 0.45), 0.75)
                if b % 2 == 1:
                    place(bellb, T + 3.5 * beat, bell(notes[3] + 24), 0.5)
            elif name == "pre":
                for i in (0, 2):
                    place(drums, T + i * beat, kick(), 0.9)
                    kicks.append(T + i * beat)
                for i in range(4):
                    place(drums, T + i * beat + beat / 2, hat(75), 0.7)
                place(bassb, T, bass(root, bar * 0.98, 0.35, 0.6), 1.0)
                place(padb, T, pad(notes, bar, 0.4 + 0.15 * b), 0.8)
                if b == 0:
                    place(fx, T, riser(4 * bar), 0.9)
                if b == nb - 1:
                    for i in range(16):
                        place(drums, T + i * s16, clap(), 0.15 + 0.5 * i / 15)
                        # 펄스파로 화음을 타고 올라가는 16분음표
                        place(chip, T + i * s16, nes_pulse(notes[i % 4] + 12 + 12 * (i // 8), s16, 0.125, 1.0, 10),
                              0.4 + 0.4 * i / 15)
            elif name == "chorus":
                for i in range(4):
                    place(drums, T + i * beat, kick(), 1.0)
                    kicks.append(T + i * beat)
                    if i % 2 == 1:
                        place(drums, T + i * beat, clap(), 0.55)
                    place(drums, T + i * beat + beat / 2, hat(16), 0.35)
                    for j in (1, 3):
                        place(drums, T + i * beat + j * s16, hat(75), 0.4)
                    for j in (1, 2, 3):
                        place(bassb, T + i * beat + j * s16, bass(root + (12 if j == 2 else 0), s16 * 0.95, 0.8), 0.9)
                    # 뒷박마다 패미컴식 아르페지오 한 번, 16분음표 끝마다 쇳소리 노이즈
                    place(chip, T + i * beat + beat / 2, nes_arp(tuple(x + 12 for x in notes[:3]), beat / 2 * 0.9), 0.9)
                    place(chip, T + i * beat + 3 * s16, nes_noise(3, 0.08, True, 2, 8), 0.3)
                place(padb, T, pad(notes, bar, 1.0), 0.8)
                for i in range(8):
                    place(bellb, T + i * beat / 2, bell(notes[ARP[i]] + 24), 0.45)
                if b in (0, 4):
                    place(fx, T, crash(), 0.6)
            elif name == "outro":
                g = 1.0 - b / nb * 0.6
                place(padb, T, pad(notes, bar, 0.3), 0.8 * g)
                for i in range(4):
                    place(bellb, T + i * beat, bell(notes[ARP[i * 2]] + 24, 1.4), 0.7 * g)

    # 패미컴 펄스 리드: 인트로 3~4마디에서 후렴 첫 줄 멜로디를 원래 옥타브로 미리 들려준다
    hook = next(L for L in tl.lines if L["sec"] == "chorus")
    shift = tl.section("intro")["t0"] + 2 * bar - tl.section("chorus")["t0"]
    for s in hook["syls"]:
        place(chip, s["t"] + shift, nes_pulse(s["m"] - tl.transpose, s["dur"] * 0.9, 0.25, 0.5, 12), 0.5)

    vocd = np.zeros(N, np.float32) if vb is not None else None  # 데포코 파트
    for L in tl.lines:
        syls = L["syls"]
        defoko = vb is not None and L["defoko"]
        prev, prev_end = None, -1.0
        for i, s in enumerate(syls):
            joined = abs(s["t"] - prev_end) < 0.02
            mp = prev if joined else None
            if defoko and s["ch"] in vb.oto:
                fit = fit_pre(vb.oto[s["ch"]], syls[i - 1]["dur"] if joined and i > 0 else None)
                nx = syls[i + 1] if i + 1 < len(syls) else None
                nxt_fit = fit_pre(vb.oto[nx["ch"]], s["dur"]) if (
                    nx and nx["ch"] in vb.oto and abs(nx["t"] - s["t"] - s["dur"]) < 0.02) else None
                sig, pre = defoko_note(vb, s["ch"], s["m"], s["dur"], mp, fit, nxt_fit)
                place(vocd, s["t"] - pre, sig)
            else:
                sig, pre = vocal(s["ch"], s["m"], s["dur"], mp)
                place(voc, s["t"] - pre, sig)
            prev, prev_end = s["m"], s["t"] + s["dur"]
    if vocd is not None:  # 데포코 음량을 정해진 크기로 맞춤 (합성 목소리 기준으로 잰 값)
        b = np.abs(vocd) > 1e-4
        if b.any():
            vocd *= VOCAL_RMS / np.sqrt((vocd[b] ** 2).mean())
        voc += vocd
        del vocd, b

    # 다 쓴 버퍼는 바로 버리면서 섞는다 (최대 메모리를 낮게 유지)
    sc = sidechain(N, kicks, beat)
    mix = drums
    mix += 0.5 * fx
    del drums, fx
    bassb *= sc
    mix += 0.9 * bassb
    del bassb
    voc = ffilt(voc, lo=180, hi=7000)
    mix += 1.5 * voc
    mix += 0.45 * reverb(voc, 1.6)
    mix += 1.5 * echo(voc, 0.75 * beat)
    del voc
    padb += 0.4 * reverb(padb, 2.2)
    padb *= sc
    mix += 0.8 * padb
    del padb
    bellb += 0.5 * reverb(bellb, 2.0)
    bellb *= 0.5 + 0.5 * sc
    mix += 0.55 * bellb
    del bellb
    chip *= 0.6 + 0.4 * sc
    mix += chip  # 패미컴 소리는 "살짝": 인트로는 다른 소리보다 약 10dB, 나머지는 12~16dB 작게
    del chip, sc

    # 브레이크: 소리를 뚝 끊고, 끊기기 직전 소리를 더듬듯 반복한 뒤 "삐—"
    brk = tl.section("break")
    i0, i1 = int(brk["t0"] * SR), int(brk["t1"] * SR)
    src = mix[i0 - int(2 * s16 * SR): i0].copy()
    mix[i0:i1] = 0
    pos = i0
    for l16 in (2, 2, 1, 1, 0.5, 0.5, 0.5, 0.5):
        n = int(l16 * s16 * SR)
        mix[pos:pos + n] += fade(src[:n].copy(), 0.002, 0.004)
        pos += n
    place(mix, brk["t0"] + 2 * beat, beep(1000, 0.9 * beat), 0.35)
    # 1절 끝 박자 더듬기
    a = int((tl.section("verse")["t1"] - beat) * SR)
    n = int(s16 * SR)
    seg = fade(mix[a:a + n].copy(), 0.002, 0.004)
    for k in range(4):
        mix[a + k * n: a + (k + 1) * n] = seg
    place(mix, tl.length, beep(1000, 0.25), 0.3)

    mix = ffilt(mix, lo=28, hi=9000, order=1)  # 고음을 살짝 깎아 먹먹하게
    mix /= max(1e-9, np.abs(mix).max())
    mix = np.tanh(1.8 * mix) / np.tanh(1.8)
    return (mix * 0.93).astype(np.float32)


def analyze(mix, fps=60, nb=24):
    """화면용: 프레임마다 음량과 24개 주파수 대역 세기 (0~1)."""
    hop, n = SR // fps, 2048
    pad_ = np.concatenate([np.zeros(n // 2, np.float32), mix.astype(np.float32), np.zeros(n, np.float32)])
    F = len(mix) // hop
    f = np.fft.rfftfreq(n, 1.0 / SR)
    edges = np.searchsorted(f, np.geomspace(40, 8000, nb + 1))
    for i in range(1, nb + 1):
        edges[i] = max(edges[i], edges[i - 1] + 1)
    win = np.hanning(n).astype(np.float32)
    rms = np.empty(F)
    mag = np.empty((F, nb))
    for a in range(0, F, 128):
        b = min(F, a + 128)
        idx = np.arange(a, b)[:, None] * hop + np.arange(n)[None, :]
        fr = pad_[idx]
        S = np.abs(np.fft.rfft(fr * win, axis=1))
        mag[a:b] = np.stack([S[:, lo:hi].mean(1) for lo, hi in zip(edges[:-1], edges[1:])], 1)
        rms[a:b] = np.sqrt((fr.astype(np.float64) ** 2).mean(1))
    db = 20 * np.log10(mag + 1e-6)
    top = np.percentile(db, 97, axis=0)
    bands = np.clip((db - (top - 36)) / 36, 0, 1)
    for i in range(1, F):
        bands[i] = np.maximum(bands[i], bands[i - 1] * 0.88)
    ldb = 20 * np.log10(rms + 1e-6)
    level = np.clip((ldb - (np.percentile(ldb, 98) - 30)) / 30, 0, 1)
    return {"fps": fps, "bands": bands, "level": level}


def write_wav(path, mix):
    pcm = (np.clip(mix, -1, 1) * 32767).astype("<i2")
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(pcm.tobytes())


# ───────────────────────────── 화면 ─────────────────────────────
BG = (10, 10, 13)
INV_BG = (165, 165, 165)
WHITE = (235, 235, 235)
RED = (255, 70, 70)


def cw(ch):
    return 2 if unicodedata.east_asian_width(ch) in "WF" else 1


def textw(s):
    return sum(cw(c) for c in s)


def gray(v):
    v = int(max(0, min(255, v)))
    return (v, v, v)


def shade(c, k):
    return tuple(int(max(0, min(255, x * k))) for x in c)


def fadebg(c, k):
    """k=1이면 원래 색, k=0이면 배경색."""
    k = max(0.0, min(1.0, k))
    return tuple(int(a * k + b * (1 - k)) for a, b in zip(c, BG))


class Screen:
    """80x24 칸. 그림은 반블록(▀)으로 한 칸에 도트 2개 → 80x48 도트."""

    def __init__(self, w=80, h=24):
        self.w, self.h, self.bg = w, h, BG
        self.pix = [[None] * w for _ in range(h * 2)]
        self.txt = {}
        self.inverted = False

    def px(self, x, y, c):
        if 0 <= x < self.w and 0 <= y < self.h * 2:
            self.pix[y][x] = c

    def fill(self, x, y, w, h, c):
        for yy in range(y, y + h):
            for xx in range(x, x + w):
                self.px(xx, yy, c)

    def rect(self, x, y, w, h, c, step=1):
        for xx in range(x, x + w, step):
            self.px(xx, y, c)
            self.px(xx, y + h - 1, c)
        for yy in range(y, y + h, step):
            self.px(x, yy, c)
            self.px(x + w - 1, yy, c)

    def line(self, x0, y0, x1, y1, c):
        dx, dy = abs(x1 - x0), -abs(y1 - y0)
        sx, sy = (1 if x0 < x1 else -1), (1 if y0 < y1 else -1)
        err = dx + dy
        while True:
            self.px(x0, y0, c)
            if x0 == x1 and y0 == y1:
                return
            e2 = 2 * err
            if e2 >= dy:
                err += dy
                x0 += sx
            if e2 <= dx:
                err += dx
                y0 += sy

    def sprite(self, x, y, rows, pal, k=1.0):
        if k <= 0.02:
            return
        for j, row in enumerate(rows):
            for i, ch in enumerate(row):
                c = pal.get(ch)
                if c is not None:
                    self.px(x + i, y + j, fadebg(c, k) if k < 1.0 else c)

    def text(self, col, row, s, c):
        for ch in s:
            w = cw(ch)
            if ch != " " and 0 <= col and col + w <= self.w and 0 <= row < self.h:
                self.txt[(col, row)] = (ch, c)
                if w == 2:
                    self.txt[(col + 1, row)] = None
            col += w

    def finalize(self):
        if not self.inverted:
            return
        self.bg = INV_BG

        def inv(c):
            return tuple(int((255 - v) * 0.7) for v in c)

        self.pix = [[inv(c) if c else None for c in row] for row in self.pix]
        self.txt = {k: (v[0], inv(v[1])) if v else None for k, v in self.txt.items()}


PHONE = [
    "..GGGGGGGG..",
    ".GGggggggGG.",
    ".Gg.dddd.gG.",
    ".Gg.dddd.gG.",
    ".Gg......gG.",
    "cGg.W.W.WgG.",
    "cGg......gG.",
    "cGg.W.W.WgG.",
    "cGg......gG.",
    "cGg.W.W.WgG.",
    ".Gg......gG.",
    ".Gg.mmmm.gG.",
    ".GGggggggGG.",
    "..GGGGGGGG..",
] + [".....pp....."] * 12

GLITCH = "░▒▓#%@&"


class Scene:
    FX, FY, FS = 28, 8, 24  # 가운데 틀 (도트 좌표)

    def __init__(self, tl, song, vis, lang="ko", defoko=False):
        self.tl, self.song, self.vis = tl, song, vis
        self.lang, self.defoko = lang, defoko
        acc = song["accent"]
        self.acc = acc
        self.phone_pal = {"G": shade(acc, 0.5), "g": shade(acc, 0.85), "d": shade(acc, 0.5),
                          "W": (200, 200, 200), "m": (110, 110, 110), "c": (170, 170, 170), "p": (110, 110, 120)}

    # ── 부품 ──
    def energy(self, t):
        v = self.vis
        i = max(0, min(len(v["level"]) - 1, int(t * v["fps"])))
        return float(v["level"][i]), v["bands"][i]

    def frame(self, scr, margin, c, step=1, dx=0, size=None):
        s = (size if size is not None else self.FS) + 2 * margin
        cx, cy = self.FX + self.FS // 2, self.FY + self.FS // 2
        scr.rect(cx - s // 2 + dx, cy - s // 2, s, s, c, step)

    def brackets(self, scr, margin, c):
        x0, y0 = self.FX - margin, self.FY - margin
        x1, y1 = self.FX + self.FS - 1 + margin, self.FY + self.FS - 1 + margin
        for (x, y, sx, sy) in ((x0, y0, 1, 1), (x1, y0, -1, 1), (x0, y1, 1, -1), (x1, y1, -1, -1)):
            for i in range(3):
                scr.px(x + sx * i, y, c)
                scr.px(x, y + sy * i, c)

    def core(self, scr, t, mode, k=1.0, dx=0, dy=0, size=10):
        """가운데 네모: 소리 크기만큼 밝아지는 꽉 찬 네모, 그 둘레의 테두리 네모, 모서리에서 깜빡이는 작은 네모."""
        if k <= 0.02 or size <= 0:
            return
        tl = self.tl
        lvl = self.energy(t)[0]
        beat = t / tl.beat
        bf, beat_in, g16 = beat % 1, int(beat) % 4, int(t / tl.s16)
        cx, cy = self.FX + self.FS // 2 + dx, self.FY + self.FS // 2 + dy

        def sq(s, c, fill=False):
            (scr.fill if fill else scr.rect)(cx - s // 2, cy - s // 2, s, s, fadebg(c, k))

        if mode == "chorus":
            for j in range(2):  # 박자마다 안쪽으로 빨려 들어가는 테두리
                ph = (bf + j / 2) % 1
                sq(int(20 - 8 * ph) // 2 * 2, gray(220 * (1 - ph)))
            sq(size, WHITE if bf < 0.15 else gray(90 + 140 * lvl), fill=True)
        else:
            if mode in ("verse", "pre"):
                sq(16, gray(120) if beat_in % 2 == 1 and bf < 0.5 else gray(45))
            sq(size, gray(50 + 120 * lvl), fill=True)
        if size >= 10:
            r = random.Random(g16 * 977 + 3)
            for ox, oy in ((-10, -10), (8, -10), (-10, 8), (8, 8)):
                if r.random() < 0.25 + 0.5 * lvl:
                    scr.fill(cx + ox, cy + oy, 2, 2, fadebg(self.acc, k))

    def phone(self, scr, k=1.0, dx=0, display=None, ring=False):
        pal = dict(self.phone_pal)
        if display:
            pal["d"] = display
        x, y = 8 + dx, 10
        scr.sprite(x, y, PHONE, pal, k)
        if ring:
            c = fadebg(self.acc, k)
            for (a, b) in ((-2, 4), (-3, 3), (13, 4), (14, 3)):
                scr.px(x + a, y + b, c)

    def tower(self, scr, k=1.0, light=False):
        cx, top, h, half = 63, 6, 30, 5
        if k <= 0.02:
            return
        c = fadebg((150, 150, 165), k)

        def hw(y):
            return round(y * half / (h - 1))

        for y in range(h):
            scr.px(cx - hw(y), top + y, c)
            scr.px(cx + hw(y), top + y, c)
        ys = [5, 11, 17, 23, 29]
        for ya, yb in zip(ys, ys[1:]):
            scr.line(cx - hw(ya), top + ya, cx + hw(yb), top + yb, c)
            scr.line(cx + hw(ya), top + ya, cx - hw(yb), top + yb, c)
            scr.line(cx - hw(yb), top + yb, cx + hw(yb), top + yb, c)
        lc = fadebg(RED, k) if light else fadebg(RED, 0.3 * k)
        scr.px(cx, top - 1, lc)
        scr.px(cx, top - 2, lc)

    def flash(self, scr, seed):
        r = random.Random(seed * 7919)
        for x in (r.randint(20, 22), r.randint(52, 53)):
            if r.random() < 0.85:
                scr.fill(x, r.randint(8, 26), 5, 5, WHITE)

    def shown(self, L, t):
        """가사 줄에서 지금까지 부른 만큼(비율)의 글자 수. 부르는 가나와 보이는 글자 수가 달라서 비율로 맞춘다."""
        units = sum(1 for c in L["text"][self.lang] if c != " ")
        sung = sum(1 for s in L["syls"] if s["t"] - 0.03 <= t)
        return (sung * units + len(L["syls"]) - 1) // len(L["syls"])

    def vlyrics(self, scr, t, secs, cols=(76, 73, 70), colors=(235, 120, 65)):
        lines = [L for L in self.tl.lines if L["sec"] in secs and L["t0"] - 0.05 <= t][-len(cols):]
        for i, L in enumerate(reversed(lines)):
            row, left = 2, self.shown(L, t)
            for ch in L["text"][self.lang]:
                if ch == " ":
                    row += 1
                    continue
                if left <= 0:
                    break
                left -= 1
                scr.text(cols[i], row, "｜" if ch == "ー" else ch, gray(colors[i]))  # 세로쓰기 장음
                row += 1

    def karaoke(self, scr, t, secs, row=19):
        lines = [L for L in self.tl.lines if L["sec"] in secs and L["t0"] - 0.4 <= t]
        if not lines:
            return
        L = lines[-1]
        text = L["text"][self.lang]
        col, left = 40 - textw(text) // 2, self.shown(L, t)
        for ch in text:
            if ch == " ":
                col += 1
                continue
            scr.text(col, row, ch, WHITE if left > 0 else gray(55))
            left -= 1
            col += cw(ch)

    def dashes(self, scr, g16, lvl, row=20, dense=False):
        r = random.Random(g16 * 131 + 7)
        x = 22
        while x < 58:
            n = min(r.randint(1, 4), 58 - x)
            hot = r.random() < 0.15 + lvl * 0.5
            scr.text(x, row, ("━" if hot else "─") * n, gray(220 if hot else 60 + 90 * lvl))
            x += n + r.randint(1, 2 if dense else 5)

    def gauge(self, scr, bands, k=1.0):
        blk = " ▁▂▃▄▅▆▇█"
        for i, v in enumerate(bands):
            lv = int(round(v * 16 * k))
            c = shade(self.acc, (0.35 + 0.65 * v) * k)
            if lv > 8:
                scr.text(28 + i, 21, blk[lv - 8], c)
            if lv > 0:
                scr.text(28 + i, 22, blk[min(8, lv)], c)

    def header(self, scr, t, glitch=None):
        title = "「" + self.song["title"][self.lang] + "」"
        if glitch is not None:
            r = random.Random(glitch)
            title = "".join(r.choice(GLITCH) if r.random() < 0.5 else c for c in "NO SIGNAL")
        scr.text(1, 0, "경계곡 MUSICBOX", gray(120))
        scr.text(40 - textw(title) // 2, 0, title, gray(200))
        tm = "▶ %d:%02d / %d:%02d" % (t // 60, t % 60, self.tl.length // 60, self.tl.length % 60)
        scr.text(79 - textw(tm), 0, tm, gray(120))
        scr.text(1, 23, "[Q] 종료", gray(90))
        sec = self.tl.section_at(t)["name"]
        later = [s["name"] for s in self.tl.sections].index(sec) >= \
            [s["name"] for s in self.tl.sections].index(self.song.get("defoko_from", "outro"))
        voice = "목소리: 데포코" if (self.defoko and later) else "목소리: 합성"
        scr.text(12, 23, voice, shade(self.acc, 0.7) if (self.defoko and later) else gray(70))
        scr.text(79 - textw("맛보기 1곡"), 23, "맛보기 1곡", gray(60))

    # ── 장면 ──
    def draw(self, scr, t):
        tl = self.tl
        sec = tl.section_at(t)
        name = sec["name"]
        st = t - sec["t0"]
        bar_in = int(st // tl.bar)
        bt = st - bar_in * tl.bar
        beat_in = min(3, int(bt // tl.beat))
        bf = (bt - beat_in * tl.beat) / tl.beat
        gbeat, g16 = int(t // tl.beat), int(t // tl.s16)
        lvl, bands = self.energy(t)
        acc = self.acc

        if t >= tl.length:  # 끝: 마지막 문장만 남는다
            k = max(0.0, 1 - (t - tl.length) / 1.2)
            self.karaoke(scr, t, ("outro",))
            for key, v in list(scr.txt.items()):
                if v:
                    scr.txt[key] = (v[0], gray(235 * k))
            return

        if name == "break":
            if beat_in < 2:  # 더듬기: 화면 반전과 떨림
                sub = int(bt / (tl.s16 / 2))
                r = random.Random(sub)
                scr.inverted = sub % 2 == 0
                dx = r.randint(-3, 3)
                self.header(scr, t, glitch=sub)
                self.frame(scr, 0, WHITE, dx=dx)
                self.core(scr, t, "break", dx=-dx, dy=r.randint(-1, 1))
                self.phone(scr, dx=r.randint(-2, 2))
                self.tower(scr, light=True)
                for _ in range(10):
                    scr.text(r.randint(2, 76), r.randint(2, 20), r.choice(GLITCH) * r.randint(1, 6), gray(r.randint(60, 200)))
            elif beat_in == 2:  # 삐—
                scr.fill(self.FX + 10, self.FY + 10, 4, 4, WHITE)
                beep = "삐" if self.lang == "ko" else "ピー"
                scr.text(40 - textw(beep) // 2, 19, beep, WHITE)
            elif (bt * 4) % 1 < 0.5:  # 정적
                scr.text(40, 11, "_", gray(200))
            return

        self.header(scr, t)
        dense = False

        if name == "intro":
            k = min(1.0, st / tl.bar)
            self.frame(scr, 0, gray(150 * k), step=2)
            scr.fill(self.FX + 7, self.FY + 7, 10, 10, gray((50 + 90 * lvl) * k))
            if bar_in >= 1:
                self.phone(scr, k=min(1.0, (st - tl.bar) / tl.bar))
            if bar_in >= 2:
                self.tower(scr, k=min(1.0, (st - 2 * tl.bar) / tl.bar), light=bar_in % 2 == 0 and bf < 0.5)
            if bar_in == 3 and beat_in == 3:
                self.brackets(scr, 4, WHITE)

        elif name in ("verse", "pre"):
            pulse = bf < 0.25
            dx = 0
            if name == "verse" and bar_in == 7 and beat_in == 3:
                dx = 2 if g16 % 2 else -2
            if name == "pre":
                for j in range(min(3, bar_in + 1)):
                    self.frame(scr, 2 + 2 * j, gray(110 - 25 * j))
                if bar_in == 3:
                    dx = random.Random(g16).randint(-1, 1)
                    dense = True
            self.frame(scr, 0, WHITE if pulse else gray(185), dx=dx)
            if pulse and name == "verse":
                self.frame(scr, 2, gray(90))
            if beat_in in (1, 3) and bf < 0.5:
                self.brackets(scr, min(8, 5 + (2 * bar_in if name == "pre" else 0)), gray(160))
            self.core(scr, t, name, dx=dx)
            beep_on = any(s["ch"] == "ぴ" and s["t"] <= t < s["t"] + s["dur"] for L in tl.lines for s in L["syls"])
            self.phone(scr, display=WHITE if beep_on else None)
            self.tower(scr, light=bf < 0.5)
            if beat_in == 0 and bf < 0.5:
                self.flash(scr, gbeat)
            self.vlyrics(scr, t, ("verse", "pre"))

        elif name == "chorus":
            if bar_in in (0, 4) and beat_in == 0 and bf < 0.12:
                scr.inverted = True
            for j in range(3):
                ph = (bf + j / 3) % 1
                self.frame(scr, int(2 + ph * 5), gray(200 * (1 - ph)))
            self.frame(scr, 0, WHITE)
            self.core(scr, t, "chorus", dy=-1 if bf < 0.25 else 0)
            shake = 1 if (g16 // 2) % 2 else -1
            self.phone(scr, dx=shake, display=WHITE if bf < 0.3 else None, ring=True)
            self.tower(scr, light=bf < 0.5)
            if beat_in in (1, 3) and bf < 0.4:
                self.flash(scr, gbeat)
            self.vlyrics(scr, t, ("chorus",), cols=(76, 73), colors=(150, 70))
            self.karaoke(scr, t, ("chorus",))
            dense = True

        elif name == "outro":
            p = st / (sec["t1"] - sec["t0"])
            k = max(0.0, 1 - p)
            line_end = tl.lines[-1]["end"]
            q = max(0.0, min(1.0, (t - line_end) / max(0.1, sec["t1"] - line_end)))
            size = max(2, int(self.FS * (1 - 0.9 * q)) // 2 * 2)
            self.frame(scr, 0, fadebg(WHITE, 1 - 0.7 * q), size=size)
            self.core(scr, t, "outro", size=min(10, size - 6),
                      k=1 - (t - line_end) / (tl.beat * 1.5) if t > line_end else 1.0)
            self.phone(scr, k=k)
            self.tower(scr, k=k, light=bf < 0.5)
            self.karaoke(scr, t, ("outro",))
            lvl *= k

        self.dashes(scr, g16, lvl, dense=dense)
        self.gauge(scr, bands, k=1.0 if name != "outro" else max(0.0, 1 - st / (sec["t1"] - sec["t0"])))


# ───────────────────────────── 터미널 ─────────────────────────────
def rgb256(c):
    r, g, b = c
    if max(r, g, b) - min(r, g, b) < 12:
        v = (r + g + b) // 3
        if v < 8:
            return 16
        if v > 247:
            return 231
        return 232 + min(23, (v - 8) * 24 // 240)
    return 16 + 36 * round(r / 255 * 5) + 6 * round(g / 255 * 5) + round(b / 255 * 5)


class Term:
    def __init__(self, truecolor=True):
        self.tc = truecolor
        self.last = None
        self.out = sys.stdout

    def _fg(self, c):
        return "\x1b[38;2;%d;%d;%dm" % c if self.tc else "\x1b[38;5;%dm" % rgb256(c)

    def _bg(self, c):
        return "\x1b[48;2;%d;%d;%dm" % c if self.tc else "\x1b[48;5;%dm" % rgb256(c)

    def open(self):
        if os.name == "nt":
            try:
                import ctypes
                k = ctypes.windll.kernel32
                k.SetConsoleOutputCP(65001)
                h = k.GetStdHandle(-11)
                mode = ctypes.c_uint32()
                if k.GetConsoleMode(h, ctypes.byref(mode)):
                    k.SetConsoleMode(h, mode.value | 0x0004)
            except Exception:
                pass
        self.out.write("\x1b[?1049h\x1b[?25l")
        self.out.flush()

    def close(self):
        self.out.write("\x1b[0m\x1b[2J\x1b[H\x1b[?25h\x1b[?1049l")
        self.out.flush()

    def draw(self, scr):
        cols, rows = shutil.get_terminal_size((80, 24))
        parts = []
        if (cols, rows) != self.last:
            parts.append("\x1b[0m" + self._bg(BG) + "\x1b[2J")
            self.last = (cols, rows)
        if cols < scr.w or rows < scr.h:
            parts.append("\x1b[H" + self._fg(WHITE) + "터미널 창을 80x24 칸 이상으로 키워 주세요 (지금 %dx%d)" % (cols, rows))
            self.out.write("".join(parts))
            self.out.flush()
            return
        ox, oy = (cols - scr.w) // 2, (rows - scr.h) // 2
        fg = bg = None
        for y in range(scr.h):
            parts.append("\x1b[%d;%dH" % (oy + y + 1, ox + 1))
            top, bot = scr.pix[2 * y], scr.pix[2 * y + 1]
            for x in range(scr.w):
                cell = scr.txt.get((x, y), 0)
                if cell is None:
                    continue
                if cell:
                    ch, c = cell
                    if bg != scr.bg:
                        bg = scr.bg
                        parts.append(self._bg(bg))
                    if fg != c:
                        fg = c
                        parts.append(self._fg(c))
                    parts.append(ch)
                    continue
                a, b = top[x] or scr.bg, bot[x] or scr.bg
                if a == b:
                    if bg != a:
                        bg = a
                        parts.append(self._bg(a))
                    parts.append(" ")
                else:
                    if fg != a:
                        fg = a
                        parts.append(self._fg(a))
                    if bg != b:
                        bg = b
                        parts.append(self._bg(b))
                    parts.append("▀")
        self.out.write("".join(parts))
        self.out.flush()


class Keys:
    def __enter__(self):
        self.fd = None
        if os.name != "nt" and sys.stdin.isatty():
            import termios
            import tty
            self.fd = sys.stdin.fileno()
            self.old = termios.tcgetattr(self.fd)
            tty.setcbreak(self.fd)
        return self

    def __exit__(self, *exc):
        if self.fd is not None:
            import termios
            termios.tcsetattr(self.fd, termios.TCSADRAIN, self.old)

    def get(self):
        if os.name == "nt":
            import msvcrt
            return msvcrt.getwch() if msvcrt.kbhit() else None
        if self.fd is None:
            return None
        import select
        r, _, _ = select.select([sys.stdin], [], [], 0)
        return sys.stdin.read(1) if r else None


class Player:
    """운영체제에 기본으로 있는 프로그램으로 WAV를 튼다."""

    def __init__(self, path):
        self.path, self.proc, self.win = path, None, False

    def start(self):
        p = self.path
        if os.name == "nt":
            import winsound
            winsound.PlaySound(p, winsound.SND_FILENAME | winsound.SND_ASYNC)
            self.win = True
            return True
        if sys.platform == "darwin":
            cmds = [["afplay", p]]
        else:
            cmds = [["paplay", p], ["pw-play", p], ["aplay", "-q", p]]
        cmds.append(["ffplay", "-nodisp", "-autoexit", "-loglevel", "quiet", p])
        for cmd in cmds:
            if shutil.which(cmd[0]):
                self.proc = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                             stderr=subprocess.DEVNULL)
                return True
        return False

    def stop(self):
        if self.win:
            import winsound
            winsound.PlaySound(None, 0)
        if self.proc and self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(1)
            except subprocess.TimeoutExpired:
                self.proc.kill()


def build(lang="ko", vb="auto"):
    tl = Timeline(SONG)
    if vb == "auto":
        vb = find_voice()
    mix = render(tl, vb)
    return tl, mix, Scene(tl, SONG, analyze(mix), lang=lang, defoko=vb is not None)


def main():
    try:
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    except Exception:
        pass
    ap = argparse.ArgumentParser(description="경계곡 뮤직박스 맛보기")
    ap.add_argument("--wav", help="소리만 WAV로 저장")
    ap.add_argument("--mute", action="store_true", help="소리 없이 화면만")
    ap.add_argument("--offset", type=float, default=0.0, help="화면 지연 (ms)")
    ap.add_argument("--256", dest="c256", action="store_true", help="256색 모드")
    ap.add_argument("--lang", choices=("ko", "ja"), default="ko", help="화면 가사: ko 한국어 번역 / ja 일본어")
    ap.add_argument("--voice", help="데포코 음원 폴더 또는 zip 경로")
    args = ap.parse_args()

    vb = find_voice(args.voice)
    if vb is None:
        print("데포코 음원을 찾지 못해 끝까지 합성 목소리로 부릅니다. (--voice 로 폴더나 zip 경로를 알려 주세요)")
    else:
        print("데포코 음원:", vb.path)
    print("곡을 합성하는 중입니다... (작은 기기에서는 1분 넘게 걸릴 수 있어요)", flush=True)
    t_build = time.time()
    tl, mix, scene = build(args.lang, vb=vb)
    print("완료 (%.1f초)" % (time.time() - t_build), flush=True)
    if args.wav:
        write_wav(args.wav, mix)
        print("저장했습니다:", args.wav)
        return

    tmp = tempfile.NamedTemporaryFile(suffix=".wav", delete=False)
    tmp.close()
    write_wav(tmp.name, mix)
    term = Term(truecolor=not args.c256 and os.environ.get("TERM_PROGRAM") != "Apple_Terminal")
    player = Player(tmp.name)
    sound = False
    try:
        with Keys() as keys:
            term.open()
            sound = not args.mute and player.start()
            t0 = time.monotonic()
            nxt = t0
            while True:
                t = time.monotonic() - t0 - args.offset / 1000.0
                if t > tl.length + 1.6:
                    break
                k = keys.get()
                if k and k in "qQ\x1b\x03":
                    break
                scr = Screen()
                scene.draw(scr, max(0.0, t))
                scr.finalize()
                term.draw(scr)
                nxt += 1 / 30
                d = nxt - time.monotonic()
                if d > 0:
                    time.sleep(d)
                else:
                    nxt = time.monotonic()
    except KeyboardInterrupt:
        pass
    finally:
        player.stop()
        term.close()
        try:
            os.unlink(tmp.name)
        except OSError:
            pass
    if not args.mute and not sound:
        print("소리를 낼 프로그램을 찾지 못해 화면만 나왔습니다. (리눅스: paplay/aplay/ffplay 중 하나 필요)")


if __name__ == "__main__":
    main()
