#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""경계곡 뮤직박스 — 맛보기 한 곡 「신호 대기」

실행:   python3 spike.py            (Python 3.8 이상 + numpy:  pip install numpy)
종료:   q 또는 Ctrl+C

옵션:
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
import time
import unicodedata
import wave

try:
    import numpy as np
except ImportError:  # pragma: no cover
    sys.exit("numpy가 필요합니다.  pip install numpy  로 설치한 뒤 다시 실행하세요.")

SR = 44100
RNG = np.random.default_rng(20261130)

# ───────────────────────────── 곡 데이터 ─────────────────────────────
# 마디마다 코드 하나. 가사 한 줄 = 2마디(16분음표 32개), 음표 하나 = 글자 하나.
SONG = {
    "title": "신호 대기",
    "bpm": 132,
    "accent": (90, 240, 160),
    "form": [
        ("intro", ["Am", "F", "G", "Am"]),
        ("verse", ["F", "G", "Em", "Am", "F", "G", "Am", "Am"]),
        ("pre", ["Dm", "Em", "F", "G"]),
        ("break", ["G"]),
        ("chorus", ["F", "G", "Am", "Bb", "F", "G", "Am", "Am"]),
        ("outro", ["F", "G", "Am", "Am"]),
    ],
    # (구간, 구간 안의 마디 위치, 가사, 멜로디 "음:16분음표길이", r = 쉼표)
    "lines": [
        ("verse", 0, "끊긴 전화가 울려요", "r:2 E5:2 E5:2 D5:2 C5:2 D5:2 E5:4 G5:2 E5:8"),
        ("verse", 2, "받으면 아무도 없죠", "r:2 D5:2 D5:2 C5:2 B4:2 C5:2 D5:2 E5:4 A4:8"),
        ("verse", 4, "수화기 너머 바다 소리", "r:2 E5:2 E5:2 G5:2 A5:2 G5:2 E5:2 D5:2 E5:4 C5:8"),
        ("verse", 6, "누군가 내 이름을 세요", "r:2 C5:2 D5:2 E5:2 E5:4 D5:2 C5:2 B4:2 C5:4 A4:8"),
        ("pre", 0, "삐 소리가 나면", "A5:8 G5:2 E5:2 D5:2 E5:2 E5:8"),
        ("pre", 2, "말씀하세요", "r:4 D5:4 E5:4 G5:4 A5:4 G5:12"),
        ("chorus", 0, "여기는 아직 신호 대기", "A5:2 A5:2 G5:2 E5:2 G5:4 A5:2 G5:2 E5:4 E5:6"),
        ("chorus", 2, "아무도 날 찾지 않아요", "E5:2 G5:2 A5:2 A5:4 G5:2 F5:2 F5:2 E5:2 D5:8"),
        ("chorus", 4, "같은 번호를 누르고", "A5:2 A5:2 G5:2 E5:2 G5:4 A5:2 G5:2 E5:8"),
        ("chorus", 6, "같은 목소리로 대답해", "A5:2 A5:2 G5:2 E5:2 D5:2 C5:2 D5:4 C5:4 A4:12"),
        ("outro", 0, "연결이 종료되었습니다", "r:4 E5:2 E5:2 E5:2 E5:2 E5:2 E5:2 E5:2 D5:2 C5:2 A4:16"),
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


def hangul(ch):
    """한글 음절이면 (초성, 중성, 종성) 번호, 아니면 None."""
    c = ord(ch) - 0xAC00
    if 0 <= c < 11172:
        return c // 588, (c % 588) // 28, c % 28
    return None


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
        for sec_name, bar_off, text, mel in song["lines"]:
            t0 = self.section(sec_name)["t0"] + bar_off * self.bar
            chars = [c for c in text if hangul(c)]
            notes, pos = [], 0.0
            for tok in mel.split():
                name, d = tok.split(":")
                if name != "r":
                    notes.append((t0 + pos * self.s16, float(d) * self.s16, note(name)))
                pos += float(d)
            if len(notes) != len(chars):
                raise ValueError(f"글자 수({len(chars)})와 음표 수({len(notes)})가 다릅니다: {text}")
            syls = [{"ch": c, "t": a, "dur": b, "m": m} for c, (a, b, m) in zip(chars, notes)]
            self.lines.append({"text": text, "sec": sec_name, "t0": syls[0]["t"],
                               "end": syls[-1]["t"] + syls[-1]["dur"], "syls": syls})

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
    t = np.arange(int(dur * SR)) / SR
    return fade(np.sin(2 * np.pi * f * t), 0.004, 0.01) * 0.6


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
JUNG = ["a", "e", "a", "e", "eo", "e", "eo", "e", "o", "a", "e", "e", "o", "u", "eo", "e", "i", "u", "eu", "i", "i"]
JUNG_GLIDE = {2: "i", 3: "i", 6: "i", 7: "i", 12: "i", 17: "i", 9: "o", 10: "o", 14: "u", 15: "u", 16: "u", 19: "eu"}
CHO_FRIC = {9: ("s", 0.07), 10: ("s", 0.08), 12: ("j", 0.045), 13: ("j", 0.035), 14: ("j", 0.06), 18: ("h", 0.05)}
CHO_PLOS = {0: 0.012, 1: 0.008, 3: 0.012, 4: 0.008, 7: 0.012, 8: 0.008, 15: 0.03, 16: 0.03, 17: 0.03}
CHO_NASAL = {2: "n", 6: "m", 5: "l"}
JONG_NASAL = {4: "n", 5: "n", 6: "n", 16: "m", 10: "m", 21: "ng"}


def vocal(ch, m, dur, m_prev=None):
    """글자 하나를 부른다. (소리, 자음이 박자보다 먼저 나오는 시간) 을 돌려준다."""
    cho, jung, jong = hangul(ch)
    pre, burst = 0.0, None
    if cho in CHO_FRIC:
        kind, bl = CHO_FRIC[cho]
        pre, burst = bl, (kind, bl)
    elif cho in CHO_PLOS:
        pre, burst = CHO_PLOS[cho], ("p", CHO_PLOS[cho])
    n = int((pre + dur) * SR)
    tv = np.arange(n) / SR - pre
    v_end = dur
    if jong and jong not in JONG_NASAL and jong not in (8, 15):
        v_end = max(dur * 0.72, dur - 0.08)  # 받침 ㄱ/ㅂ/ㅅ 등은 소리를 짧게 끊음
    start = m_prev if m_prev is not None else m - 0.8
    semi = m + (start - m) * np.exp(-np.clip(tv, 0, None) / 0.018)
    semi = semi + 0.32 * np.clip((tv - 0.2) / 0.25, 0, 1) * np.sin(2 * np.pi * 5.4 * tv)
    f0 = 440.0 * 2 ** ((semi - 69) / 12)
    ph = 2 * np.pi * np.cumsum(f0) / SR

    def fa(v):
        return np.array(VF[v][0], float)[:, None], np.array(VF[v][1], float)[:, None]

    F, A = fa(JUNG[jung])
    F, A = np.repeat(F, n, 1), np.repeat(A, n, 1)
    on = JUNG_GLIDE.get(jung) or CHO_NASAL.get(cho)
    if on:
        w = np.clip(tv / 0.07, 0, 1)
        Fo, Ao = fa(on)
        F, A = Fo * (1 - w) + F * w, Ao * (1 - w) + A * w
    coda = JONG_NASAL.get(jong) or ("l" if jong in (8, 15) else None)
    if coda:
        w = np.clip((tv - v_end * 0.65) / max(0.03, v_end * 0.2), 0, 1)
        Fc, Ac = fa(coda)
        F, A = F * (1 - w) + Fc * w, A * (1 - w) + Ac * w
    bw = np.maximum(np.array([110.0, 140.0, 260.0])[:, None], 0.5 * f0[None, :])
    A = A * np.array([1.0, 1.0, 1.8])[:, None]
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


def render(tl):
    N = int((tl.length + 2.5) * SR)
    # 곡 길이만큼의 버퍼는 메모리를 많이 먹으니 float32로 (512MB 기기에서도 돌아가게)
    drums, bassb, padb, bellb, voc, fx = (np.zeros(N, np.float32) for _ in range(6))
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

    for L in tl.lines:
        prev, prev_end = None, -1.0
        for s in L["syls"]:
            mp = prev if abs(s["t"] - prev_end) < 0.02 else None
            sig, pre = vocal(s["ch"], s["m"], s["dur"], mp)
            place(voc, s["t"] - pre, sig)
            prev, prev_end = s["m"], s["t"] + s["dur"]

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
    del bellb, sc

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


GIRL = [
    ".....hhhhhh.....",
    "...hhhHHHhhhh...",
    "..hhHHhhhhhhhh..",
    ".hhhhhhhhhhhhhh.",
    ".hhhsssssssshhh.",
    ".hhsssssssssshh.",
    ".hhseesssseeshh.",
    ".hhseesssseeshh.",
    ".hhsrsssssrsshh.",
    "..hhsssssssshh..",
    "...hhGGGGGGhh...",
    "...GGggggggGG...",
    "..GggggWWggggG..",
    "..GggggggggggG..",
    ".sGggggWWggggGs.",
    "..GggggggggggG..",
    "..GGGGGGGGGGGG..",
    "....ll....ll....",
    "....ll....ll....",
    "...kkk....kkk...",
]
GIRL_BLINK = GIRL[:6] + [".hhsssssssssshh.", ".hhseesssseeshh."] + GIRL[8:]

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

    def __init__(self, tl, song, vis):
        self.tl, self.song, self.vis = tl, song, vis
        acc = song["accent"]
        self.acc = acc
        self.girl_pal = {"h": (58, 64, 92), "H": (120, 132, 176), "s": (250, 222, 204), "e": (40, 36, 60),
                         "r": (240, 150, 160), "G": shade(acc, 0.55), "g": acc, "W": (240, 240, 240),
                         "l": (70, 70, 84), "k": (120, 120, 132)}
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

    def girl(self, scr, t, k=1.0, dx=0, dy=0):
        rows = GIRL_BLINK if (t % 3.7) < 0.13 else GIRL
        scr.sprite(self.FX + 4 + dx, self.FY + 2 + dy, rows, self.girl_pal, k)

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

    def vlyrics(self, scr, t, secs, cols=(76, 73, 70), colors=(235, 120, 65)):
        lines = [L for L in self.tl.lines if L["sec"] in secs and L["t0"] - 0.05 <= t][-len(cols):]
        for i, L in enumerate(reversed(lines)):
            row, si = 2, 0
            for ch in L["text"]:
                if ch == " ":
                    row += 1
                    continue
                if L["syls"][si]["t"] - 0.03 > t:
                    break
                si += 1
                scr.text(cols[i], row, ch, gray(colors[i]))
                row += 1

    def karaoke(self, scr, t, secs, row=19):
        lines = [L for L in self.tl.lines if L["sec"] in secs and L["t0"] - 0.4 <= t]
        if not lines:
            return
        L = lines[-1]
        col, si = 40 - textw(L["text"]) // 2, 0
        for ch in L["text"]:
            if ch == " ":
                col += 1
                continue
            sung = L["syls"][si]["t"] - 0.03 <= t
            si += 1
            scr.text(col, row, ch, WHITE if sung else gray(55))
            col += 2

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
        title = "「" + self.song["title"] + "」"
        if glitch is not None:
            r = random.Random(glitch)
            title = "".join(r.choice(GLITCH) if r.random() < 0.5 else c for c in "NO SIGNAL")
        scr.text(1, 0, "경계곡 MUSICBOX", gray(120))
        scr.text(40 - textw(title) // 2, 0, title, gray(200))
        tm = "▶ %d:%02d / %d:%02d" % (t // 60, t % 60, self.tl.length // 60, self.tl.length % 60)
        scr.text(79 - textw(tm), 0, tm, gray(120))
        scr.text(1, 23, "[Q] 종료", gray(90))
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
                self.girl(scr, t, dx=-dx, dy=r.randint(-1, 1))
                self.phone(scr, dx=r.randint(-2, 2))
                self.tower(scr, light=True)
                for _ in range(10):
                    scr.text(r.randint(2, 76), r.randint(2, 20), r.choice(GLITCH) * r.randint(1, 6), gray(r.randint(60, 200)))
            elif beat_in == 2:  # 삐—
                scr.fill(self.FX + 10, self.FY + 10, 4, 4, WHITE)
                scr.text(39, 19, "삐", WHITE)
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
            self.girl(scr, t, dx=dx)
            beep_on = any(s["ch"] == "삐" and s["t"] <= t < s["t"] + s["dur"] for L in tl.lines for s in L["syls"])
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
            self.girl(scr, t, dy=-1 if bf < 0.25 else 0)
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
            self.girl(scr, t, k=1 - (t - line_end) / (tl.beat * 1.5) if t > line_end else 1.0)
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


def build():
    tl = Timeline(SONG)
    mix = render(tl)
    return tl, mix, Scene(tl, SONG, analyze(mix))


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
    args = ap.parse_args()

    print("곡을 합성하는 중입니다... (작은 기기에서는 1분 넘게 걸릴 수 있어요)", flush=True)
    t_build = time.time()
    tl, mix, scene = build()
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
