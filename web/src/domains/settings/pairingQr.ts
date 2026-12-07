export interface PairingQrCode {
  qrPath: string;
  qrSize: number;
}

/** Encodes a short URL or pairing link into an SVG path and module grid size. */
export function encodePairingQr(value: string): PairingQrCode {
  const data = [...new TextEncoder().encode(value)];
  const qrSize = data.length <= 106 ? 37 : data.length <= 271 ? 57 : data.length <= 858 ? 97 : 177;
  if (!data.length || data.length > 2953) {
    return { qrPath: "", qrSize };
  }
  const version = data.length <= 106 ? 5 : data.length <= 271 ? 10 : data.length <= 858 ? 20 : 40;
  const dataWords = { 5: 108, 10: 274, 20: 861, 40: 2956 }[version]!;
  const eccWords = { 5: 26, 10: 18, 20: 28, 40: 30 }[version]!;
  const bits: number[] = [];
  function append(number: number, count: number) {
    for (let index = count - 1; index >= 0; index--) {
      bits.push((number >>> index) & 1);
    }
  }
  append(4, 4);
  append(data.length, version >= 10 ? 16 : 8);
  for (const byte of data) {
    append(byte, 8);
  }
  append(0, Math.min(4, dataWords * 8 - bits.length));
  while (bits.length % 8) {
    bits.push(0);
  }
  const words: number[] = [];
  for (let index = 0; index < bits.length; index += 8) {
    words.push(bits.slice(index, index + 8).reduce((result, bit) => (result << 1) | bit, 0));
  }
  let paddingIndex = 0;
  while (words.length < dataWords) {
    words.push(paddingIndex++ % 2 === 0 ? 0xec : 0x11);
  }
  function multiply(left: number, right: number) {
    let result = 0;
    for (let index = 7; index >= 0; index--) {
      result = (result << 1) ^ ((result >>> 7) * 0x11d);
      result ^= ((right >>> index) & 1) * left;
    }
    return result;
  }
  let divisor = [1];
  let root = 1;
  for (let index = 0; index < eccWords; index++) {
    const next = Array<number>(divisor.length + 1).fill(0);
    for (let position = 0; position < divisor.length; position++) {
      next[position] ^= divisor[position];
      next[position + 1] ^= multiply(divisor[position], root);
    }
    divisor = next;
    root = multiply(root, 2);
  }
  const blockLengths =
    version === 5
      ? [108]
      : version === 10
        ? [68, 68, 69, 69]
        : version === 20
          ? [...Array<number>(3).fill(107), ...Array<number>(5).fill(108)]
          : [...Array<number>(19).fill(118), ...Array<number>(6).fill(119)];
  const blocks: number[][] = [];
  const checksums: number[][] = [];
  let wordOffset = 0;
  for (const length of blockLengths) {
    const block = words.slice(wordOffset, wordOffset + length);
    wordOffset += length;
    const remainder = Array<number>(eccWords).fill(0);
    for (const word of block) {
      const factor = word ^ remainder.shift()!;
      remainder.push(0);
      for (let index = 0; index < eccWords; index++) {
        remainder[index] ^= multiply(divisor[index + 1], factor);
      }
    }
    blocks.push(block);
    checksums.push(remainder);
  }
  const interleaved: number[] = [];
  for (let index = 0; index < Math.max(...blockLengths); index++) {
    for (const block of blocks) {
      if (index < block.length) {
        interleaved.push(block[index]);
      }
    }
  }
  for (let index = 0; index < eccWords; index++) {
    for (const block of checksums) {
      interleaved.push(block[index]);
    }
  }
  const payload = interleaved.flatMap((word) =>
    Array.from({ length: 8 }, (_, index) => (word >>> (7 - index)) & 1),
  );
  const size = version * 4 + 17;
  const modules = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
  const reserved = Array.from({ length: size }, () => Array<boolean>(size).fill(false));
  function set(x: number, y: number, dark: boolean) {
    if (x >= 0 && x < size && y >= 0 && y < size) {
      modules[y][x] = dark;
      reserved[y][x] = true;
    }
  }
  for (const [centerX, centerY] of [
    [3, 3],
    [size - 4, 3],
    [3, size - 4],
  ]) {
    for (let dy = -4; dy <= 4; dy++) {
      for (let dx = -4; dx <= 4; dx++) {
        const distance = Math.max(Math.abs(dx), Math.abs(dy));
        set(centerX + dx, centerY + dy, distance !== 2 && distance !== 4);
      }
    }
  }
  for (let index = 8; index < size - 8; index++) {
    set(6, index, index % 2 === 0);
    set(index, 6, index % 2 === 0);
  }
  const alignment =
    version === 5
      ? [6, 30]
      : version === 10
        ? [6, 28, 50]
        : version === 20
          ? [6, 34, 62, 90]
          : [6, 30, 58, 86, 114, 142, 170];
  for (const y of alignment) {
    for (const x of alignment) {
      if ((x === 6 && (y === 6 || y === size - 7)) || (x === size - 7 && y === 6)) {
        continue;
      }
      for (let dy = -2; dy <= 2; dy++) {
        for (let dx = -2; dx <= 2; dx++) {
          set(x + dx, y + dy, Math.max(Math.abs(dx), Math.abs(dy)) !== 1);
        }
      }
    }
  }
  if (version >= 7) {
    let versionRemainder = version;
    for (let index = 0; index < 12; index++) {
      versionRemainder = (versionRemainder << 1) ^ (((versionRemainder >>> 11) & 1) * 0x1f25);
    }
    const versionBits = (version << 12) | versionRemainder;
    for (let index = 0; index < 18; index++) {
      const dark = Boolean((versionBits >>> index) & 1);
      const x = size - 11 + (index % 3);
      const y = Math.floor(index / 3);
      set(x, y, dark);
      set(y, x, dark);
    }
  }
  const formatData = 8;
  let remainderBits = formatData;
  for (let index = 0; index < 10; index++) {
    remainderBits = (remainderBits << 1) ^ (((remainderBits >>> 9) & 1) * 0x537);
  }
  const format = ((formatData << 10) | remainderBits) ^ 0x5412;
  const formatBit = (index: number) => Boolean((format >>> index) & 1);
  for (let index = 0; index <= 5; index++) {
    set(8, index, formatBit(index));
  }
  set(8, 7, formatBit(6));
  set(8, 8, formatBit(7));
  set(7, 8, formatBit(8));
  for (let index = 9; index < 15; index++) {
    set(14 - index, 8, formatBit(index));
  }
  for (let index = 0; index < 8; index++) {
    set(size - 1 - index, 8, formatBit(index));
  }
  for (let index = 8; index < 15; index++) {
    set(8, size - 15 + index, formatBit(index));
  }
  set(8, size - 8, true);
  let cursor = 0;
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) {
      right = 5;
    }
    for (let vertical = 0; vertical < size; vertical++) {
      const y = ((right + 1) & 2) === 0 ? size - 1 - vertical : vertical;
      for (let offset = 0; offset < 2; offset++) {
        const x = right - offset;
        if (!reserved[y][x]) {
          modules[y][x] = Boolean((payload[cursor++] ?? 0) ^ ((x + y) % 2 === 0 ? 1 : 0));
        }
      }
    }
  }
  const qrPath = modules
    .flatMap((row, y) => row.flatMap((dark, x) => (dark ? [`M${x} ${y}h1v1h-1z`] : [])))
    .join("");
  return { qrPath, qrSize };
}
