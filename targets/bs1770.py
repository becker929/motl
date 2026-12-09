"""The reference for the wav_tools target (targets/wav_tools/README.md):
reading and writing WAV files, and integrated loudness by ITU-R BS.1770-4.

Standard library only. make_fixtures.py writes the fixtures' expected
results with it, and check.py measures a program's output with it.

    python3 -I targets/bs1770.py FILE.wav      # loudness and peak
"""
import math
import os
import struct
import sys

PCM, FLOAT, EXTENSIBLE = 1, 3, 0xFFFE
# The GUID tail shared by the extensible subformats (KSDATAFORMAT_SUBTYPE_*).
GUID_TAIL = b'\x00\x00\x00\x00\x10\x00\x80\x00\x00\xaa\x00\x38\x9b\x71'


class WavError(Exception):
    """`kind` is what the brief prints: `not a WAV file` or `unsupported format`."""

    def __init__(self, kind):
        super().__init__(kind)
        self.kind = kind


class Wav:
    """channels, rate, kind ('int' or 'float'), bits (16, 24 or 32), and
    samples: one list of floats per channel, full scale 1.0."""

    def __init__(self, channels, rate, kind, bits, samples):
        self.channels, self.rate, self.kind, self.bits, self.samples = channels, rate, kind, bits, samples

    def frames(self):
        return len(self.samples[0]) if self.samples else 0


def read_wav(path):
    data = open(path, 'rb').read()
    if len(data) < 12 or data[0:4] != b'RIFF' or data[8:12] != b'WAVE':
        raise WavError('not a WAV file')
    fmt = body = None
    at = 12
    while at + 8 <= len(data):
        cid, size = data[at:at + 4], struct.unpack_from('<I', data, at + 4)[0]
        chunk = data[at + 8:at + 8 + size]
        if len(chunk) < size:
            raise WavError('not a WAV file')
        if cid == b'fmt ' and fmt is None:
            fmt = chunk
        elif cid == b'data' and body is None:
            body = chunk
        at += 8 + size + (size & 1)
    if fmt is None or body is None or len(fmt) < 16:
        raise WavError('not a WAV file')
    tag, channels, rate, _, align, bits = struct.unpack_from('<HHIIHH', fmt, 0)
    if tag == EXTENSIBLE:
        if len(fmt) < 40 or fmt[26:40] != GUID_TAIL:
            raise WavError('unsupported format')
        tag = struct.unpack_from('<H', fmt, 24)[0]
    if (tag, bits) == (PCM, 16):
        kind = 'int'
    elif (tag, bits) == (PCM, 24):
        kind = 'int'
    elif (tag, bits) == (FLOAT, 32):
        kind = 'float'
    else:
        raise WavError('unsupported format')
    width = bits // 8
    if channels not in (1, 2) or align != channels * width or rate == 0 or rate % 10 != 0:
        raise WavError('unsupported format')
    n = len(body) // align
    samples = [[0.0] * n for _ in range(channels)]
    for i in range(n):
        for c in range(channels):
            o = i * align + c * width
            if bits == 16:
                v = struct.unpack_from('<h', body, o)[0] / 32768.0
            elif bits == 24:
                v = int.from_bytes(body[o:o + 3], 'little', signed=True) / 8388608.0
            else:
                v = struct.unpack_from('<f', body, o)[0]
            samples[c][i] = v
    return Wav(channels, rate, kind, bits, samples)


def encode(w):
    """The sample bytes of `w`: integers rounded to nearest, ties to even,
    and clamped to the format's range."""
    out = bytearray()
    full = {16: 32768, 24: 8388608}.get(w.bits)
    for i in range(w.frames()):
        for c in range(w.channels):
            v = w.samples[c][i]
            if w.kind == 'float':
                out += struct.pack('<f', v)
            else:
                q = max(-full, min(full - 1, round(v * full)))
                out += q.to_bytes(w.bits // 8, 'little', signed=True)
    return bytes(out)


def header(channels, rate, kind, bits, data_bytes, extra=b''):
    """A canonical header: RIFF, a 16-byte fmt chunk, `extra` chunks, data."""
    tag = FLOAT if kind == 'float' else PCM
    align = channels * bits // 8
    fmt = struct.pack('<HHIIHH', tag, channels, rate, rate * align, align, bits)
    size = 4 + 8 + len(fmt) + len(extra) + 8 + data_bytes + (data_bytes & 1)
    return b'RIFF' + struct.pack('<I', size) + b'WAVE' + b'fmt ' + struct.pack('<I', len(fmt)) + fmt + extra + \
        b'data' + struct.pack('<I', data_bytes)


def write_wav(path, w):
    body = encode(w)
    with open(path, 'wb') as f:
        f.write(header(w.channels, w.rate, w.kind, w.bits, len(body)) + body + (b'\x00' if len(body) & 1 else b''))


def k_weighting(rate):
    """The two biquads of BS.1770's K-weighting for `rate`, as (b0, b1, b2,
    a1, a2): a high shelf, then a high-pass. At 48 kHz they are the
    standard's own coefficients; at other rates, the same analog filters
    by the bilinear transform (as libebur128 computes them)."""
    f0, gain, q = 1681.974450955533, 3.999843853973347, 0.7071752369554196
    k = math.tan(math.pi * f0 / rate)
    vh = math.pow(10.0, gain / 20.0)
    vb = math.pow(vh, 0.4996667741545416)
    a0 = 1.0 + k / q + k * k
    shelf = ((vh + vb * k / q + k * k) / a0, 2.0 * (k * k - vh) / a0, (vh - vb * k / q + k * k) / a0,
             2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0)
    f0, q = 38.13547087602444, 0.5003270373238773
    k = math.tan(math.pi * f0 / rate)
    a0 = 1.0 + k / q + k * k
    high_pass = (1.0, -2.0, 1.0, 2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0)
    return shelf, high_pass


def biquad(x, coefficients):
    """Direct form I, from rest."""
    b0, b1, b2, a1, a2 = coefficients
    y = [0.0] * len(x)
    x1 = x2 = y1 = y2 = 0.0
    for i, v in enumerate(x):
        out = b0 * v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2
        x2, x1, y2, y1 = x1, v, y1, out
        y[i] = out
    return y


def blocks(w):
    """Each 400 ms block's mean square summed over channels (BS.1770's
    weights are 1 for left, right and mono), blocks starting every 100 ms."""
    shelf, high_pass = k_weighting(w.rate)
    length, step = w.rate * 4 // 10, w.rate // 10
    count = (w.frames() - length) // step + 1 if w.frames() >= length else 0
    power = [0.0] * count
    for ch in w.samples:
        y = biquad(biquad(ch, shelf), high_pass)
        squares = [0.0] * (len(y) + 1)  # running sums, for every block at once
        total = 0.0
        for i, v in enumerate(y):
            total += v * v
            squares[i + 1] = total
        for j in range(count):
            power[j] += (squares[j * step + length] - squares[j * step]) / length
    return power


def loudness_of(power):
    return -0.691 + 10.0 * math.log10(power) if power > 0.0 else -math.inf


def integrated(w):
    """Integrated loudness in LUFS, or None when no block passes the gates."""
    power = blocks(w)
    gated = [z for z in power if loudness_of(z) > -70.0]
    if not gated:
        return None
    relative = loudness_of(sum(gated) / len(gated)) - 10.0
    kept = [z for z in gated if loudness_of(z) > relative]
    if not kept:
        return None
    return loudness_of(sum(kept) / len(kept))


def peak(w):
    """The sample peak in dBFS, or -inf for digital silence."""
    top = max((abs(v) for ch in w.samples for v in ch), default=0.0)
    return 20.0 * math.log10(top) if top > 0.0 else -math.inf


def normalize(w, target):
    """(gain in dB, limited, the gained Wav) for an integer target in LUFS,
    with the sample peak held at -1 dBFS (targets/wav_tools/README.md).
    None when the file is silent."""
    measured = integrated(w)
    if measured is None:
        return None
    gain = target - measured
    top = peak(w)
    limited = top + gain > -1.0
    if limited:
        gain = -1.0 - top
    linear = math.pow(10.0, gain / 20.0)
    if w.kind == 'float':
        # the program computes in f64 and stores f32
        samples = [[struct.unpack('<f', struct.pack('<f', v * linear))[0] for v in ch] for ch in w.samples]
    else:
        samples = [[v * linear for v in ch] for ch in w.samples]
    return gain, limited, Wav(w.channels, w.rate, w.kind, w.bits, samples)


# The commands check.py runs, in this order, in a fresh copy of the fixtures.
COMMANDS = [
    ['measure', 'voice_16.wav'],
    ['measure', 'drums_24.wav'],
    ['measure', 'pad_float.wav'],
    ['measure', 'quiet_tail_16.wav'],
    ['measure', 'silence_16.wav'],
    ['measure', 'short_16.wav'],
    ['measure', 'not_a_wav.wav'],
    ['measure', 'eight_bit.wav'],
    ['measure', 'missing.wav'],
    ['normalize', 'voice_16.wav', 'voice_out.wav', '-16'],
    ['normalize', 'drums_24.wav', 'drums_out.wav', '-14'],
    ['normalize', 'pad_float.wav', 'pad_out.wav', '-23'],
    ['normalize', 'quiet_tail_16.wav', 'quiet_out.wav', '-18'],
    ['normalize', 'silence_16.wav', 'silence_out.wav', '-16'],
    ['normalize', 'voice_16.wav', 'pad_float.wav', '-16'],
    ['normalize', 'voice_16.wav', 'loud_out.wav', 'loud'],
    ['measure'],
]


def hundredths(x):
    return '%.2f' % x


def expected(folder, args):
    """What the brief says `wav_tools ARGS` prints, and its exit status."""
    usage = 'usage: wav_tools measure FILE\n       wav_tools normalize FILE OUTPUT TARGET\n'
    if not args or args[0] not in ('measure', 'normalize') or len(args) != (2 if args[0] == 'measure' else 4):
        return usage, 2
    if args[0] == 'normalize':
        t = args[3]
        digits = t[1:] if t.startswith('-') else t
        if not digits.isdigit() or len(digits) > 3:
            return usage, 2
    path = os.path.join(folder, args[1])
    if not os.path.exists(path):
        return "can't open the file\n", 1
    try:
        w = read_wav(path)
    except WavError as e:
        return e.kind + '\n', 1
    if args[0] == 'measure':
        L = integrated(w)
        if L is None:
            return 'silent\n', 0
        return 'loudness %s LUFS, peak %s dBFS\n' % (hundredths(L), hundredths(peak(w))), 0
    result = normalize(w, int(args[3]))
    if result is None:
        return 'silent\n', 1
    if os.path.exists(os.path.join(folder, args[2])):
        return "can't write the output\n", 1
    gain, limited, _ = result
    return 'gain %s dB%s\n' % (hundredths(gain), ', limited' if limited else ''), 0


def main(argv):
    for path in argv:
        try:
            w = read_wav(path)
        except WavError as e:
            print('%s: %s' % (path, e.kind))
            continue
        L = integrated(w)
        print('%s: %s, peak %.2f dBFS, %d Hz, %d channels, %s %d' % (
            path, 'silent' if L is None else 'loudness %.2f LUFS' % L, peak(w), w.rate, w.channels, w.kind, w.bits))


if __name__ == '__main__':
    main(sys.argv[1:])
