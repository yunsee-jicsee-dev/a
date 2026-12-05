# spike3d: 3D 속도 시험 프로그램 (시험 후 지울 코드)

RustyWorm 3D 버전을 만들기 전에, **파이가 CPU만으로 3D 블록 세상을 얼마나 빨리 그릴 수 있는지** 재 보는 시험 프로그램입니다.
진짜 프로그램이 아니고, 결과를 보고 해상도와 그래픽 수준을 정한 뒤 지울 코드예요.

블록으로 된 방이 천천히 돌고, 가운데 먹이 둘레를 분홍색 선충(지금은 임시 모양)이 꿈틀대며 돕니다.
왼쪽 위에 초당 프레임 수(FPS)와 한 장을 그리는 시간(DRAW), 화면에 보내는 시간(SEND)이 나와요.

## 실행

**파이 데스크톱의 터미널**(VNC 화면 안)에서 실행해야 합니다. SSH로 접속한 터미널에서는 창을 띄울 수 없어요.

1. `uname -m`을 실행합니다. `aarch64`가 나오면 64비트용을, `armv7l`이 나오면 32비트용을 받으세요.

64비트:
```bash
wget -O spike3d https://github.com/yunsee-jicsee-dev/a/raw/claude-and-jicsee/keen-meitner-0gtsta/rustyworm/spike3d/dist/spike3d-arm64
```

32비트:
```bash
wget -O spike3d https://github.com/yunsee-jicsee-dev/a/raw/claude-and-jicsee/keen-meitner-0gtsta/rustyworm/spike3d/dist/spike3d-armhf
```

2. 실행 권한을 줍니다.

```bash
chmod +x spike3d
```

3. 벤치마크를 돌립니다. 크기 6가지를 코어 전부와 코어 하나로 번갈아 그려 보는데, 45초쯤 걸려요.

```bash
./spike3d --bench
```

끝나면 터미널에 `=== ... copy from here ===`부터 `=== to here ===`까지 표가 나옵니다. 그 부분을 복사해서 붙여 주세요.
돌아가는 동안 화면이 어떻게 보였는지(부드러웠는지, 끊겼는지)도 한 줄 적어 주시면 좋아요.

## 그냥 구경하기

```bash
./spike3d
```

| 키 | 동작 |
|---|---|
| `1`~`6` | 크기 바꾸기 (`1`: 320×200을 2배로 키워 보기 … `6`: 1280×800) |
| `t` | 코어 전부 / 코어 하나 |
| `b` | 벤치마크 |
| 스페이스 | 일시정지 |
| `q` / `Esc` | 종료 |
