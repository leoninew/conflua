export interface QrMatrix {
  readonly version: number;
  readonly size: number;
  readonly modules: readonly (readonly boolean[])[];
}

export interface QrSvgGeometry {
  readonly version: number;
  readonly size: number;
  readonly quietZone: number;
  readonly viewBox: string;
  readonly pathData: string;
}

interface VersionEcSpec {
  readonly ecPerBlock: number;
  readonly group1Blocks: number;
  readonly group1DataCw: number;
  readonly group2Blocks: number;
  readonly group2DataCw: number;
}

// ISO/IEC 18004 Table 9 — Versions 1..10 at Error Correction Level M
const VERSION_M_SPECS: readonly VersionEcSpec[] = [
  { ecPerBlock: 10, group1Blocks: 1, group1DataCw: 16, group2Blocks: 0, group2DataCw: 0 }, // V1
  { ecPerBlock: 16, group1Blocks: 1, group1DataCw: 28, group2Blocks: 0, group2DataCw: 0 }, // V2
  { ecPerBlock: 26, group1Blocks: 1, group1DataCw: 44, group2Blocks: 0, group2DataCw: 0 }, // V3
  { ecPerBlock: 18, group1Blocks: 2, group1DataCw: 32, group2Blocks: 0, group2DataCw: 0 }, // V4
  { ecPerBlock: 24, group1Blocks: 2, group1DataCw: 43, group2Blocks: 0, group2DataCw: 0 }, // V5
  { ecPerBlock: 16, group1Blocks: 4, group1DataCw: 27, group2Blocks: 0, group2DataCw: 0 }, // V6
  { ecPerBlock: 18, group1Blocks: 4, group1DataCw: 31, group2Blocks: 0, group2DataCw: 0 }, // V7
  { ecPerBlock: 22, group1Blocks: 2, group1DataCw: 38, group2Blocks: 2, group2DataCw: 39 }, // V8
  { ecPerBlock: 22, group1Blocks: 3, group1DataCw: 36, group2Blocks: 2, group2DataCw: 37 }, // V9
  { ecPerBlock: 26, group1Blocks: 4, group1DataCw: 43, group2Blocks: 1, group2DataCw: 44 }, // V10
];

// ISO/IEC 18004 Table E.1 — Alignment pattern center coordinates for Versions 1..10
const ALIGNMENT_CENTERS: readonly (readonly number[])[] = [
  [], // V1
  [6, 18], // V2
  [6, 22], // V3
  [6, 26], // V4
  [6, 30], // V5
  [6, 34], // V6
  [6, 22, 38], // V7
  [6, 24, 42], // V8
  [6, 26, 46], // V9
  [6, 28, 50], // V10
];

const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);

(() => {
  let x = 1;
  for (let i = 0; i < 255; i += 1) {
    GF_EXP[i] = x;
    GF_LOG[x] = i;
    x <<= 1;
    if (x & 0x100) {
      x ^= 0x11d;
    }
  }
  for (let i = 255; i < 512; i += 1) {
    GF_EXP[i] = GF_EXP[i - 255]!;
  }
})();

function gfMul(a: number, b: number): number {
  if (a === 0 || b === 0) {
    return 0;
  }
  return GF_EXP[GF_LOG[a]! + GF_LOG[b]!]!;
}

function buildRsGenerator(ecCount: number): Uint8Array {
  let poly = new Uint8Array([1]);
  for (let i = 0; i < ecCount; i += 1) {
    const next = new Uint8Array(poly.length + 1);
    const root = GF_EXP[i]!;
    for (let j = 0; j < poly.length; j += 1) {
      next[j] = (next[j]! ^ poly[j]!) & 0xff;
      next[j + 1] = (next[j + 1]! ^ gfMul(poly[j]!, root)) & 0xff;
    }
    poly = next;
  }
  return poly;
}

function computeRsRemainder(data: Uint8Array, ecCount: number): Uint8Array {
  const generator = buildRsGenerator(ecCount);
  const buffer = new Uint8Array(data.length + ecCount);
  buffer.set(data);
  for (let i = 0; i < data.length; i += 1) {
    const factor = buffer[i]!;
    if (factor === 0) {
      continue;
    }
    for (let j = 0; j < generator.length; j += 1) {
      buffer[i + j] = (buffer[i + j]! ^ gfMul(generator[j]!, factor)) & 0xff;
    }
  }
  return buffer.slice(data.length);
}

function totalDataCodewords(spec: VersionEcSpec): number {
  return spec.group1Blocks * spec.group1DataCw + spec.group2Blocks * spec.group2DataCw;
}

function byteCountBits(version: number): number {
  return version <= 9 ? 8 : 16;
}

function selectVersion(byteLength: number): number {
  for (let version = 1; version <= VERSION_M_SPECS.length; version += 1) {
    const spec = VERSION_M_SPECS[version - 1]!;
    const capacityBits = totalDataCodewords(spec) * 8;
    const neededBits = 4 + byteCountBits(version) + byteLength * 8;
    if (neededBits <= capacityBits) {
      return version;
    }
  }
  throw new Error(`QR payload exceeds Version 10 Level M capacity (${byteLength} bytes).`);
}

function encodeDataCodewords(bytes: Uint8Array, version: number): Uint8Array {
  const spec = VERSION_M_SPECS[version - 1]!;
  const dataCwCount = totalDataCodewords(spec);
  const totalBits = dataCwCount * 8;
  const bits: number[] = [];

  const pushBits = (value: number, width: number): void => {
    for (let shift = width - 1; shift >= 0; shift -= 1) {
      bits.push((value >>> shift) & 1);
    }
  };

  // Byte mode indicator (0100) + character count
  pushBits(0b0100, 4);
  pushBits(bytes.length, byteCountBits(version));
  for (const byte of bytes) {
    pushBits(byte, 8);
  }

  // Up to 4 zero terminator bits
  const terminatorLen = Math.min(4, totalBits - bits.length);
  for (let i = 0; i < terminatorLen; i += 1) {
    bits.push(0);
  }

  // Pad to byte boundary
  while (bits.length % 8 !== 0) {
    bits.push(0);
  }

  const codewords = new Uint8Array(dataCwCount);
  const byteLen = bits.length / 8;
  for (let i = 0; i < byteLen; i += 1) {
    let value = 0;
    for (let b = 0; b < 8; b += 1) {
      value = (value << 1) | bits[i * 8 + b]!;
    }
    codewords[i] = value;
  }

  const padBytes = [0xec, 0x11];
  for (let i = byteLen, padIndex = 0; i < dataCwCount; i += 1, padIndex += 1) {
    codewords[i] = padBytes[padIndex % 2]!;
  }
  return codewords;
}

function buildFinalBitStream(dataCodewords: Uint8Array, version: number): boolean[] {
  const spec = VERSION_M_SPECS[version - 1]!;
  const dataBlocks: Uint8Array[] = [];
  const ecBlocks: Uint8Array[] = [];

  let offset = 0;
  for (let b = 0; b < spec.group1Blocks; b += 1) {
    const block = dataCodewords.slice(offset, offset + spec.group1DataCw);
    dataBlocks.push(block);
    ecBlocks.push(computeRsRemainder(block, spec.ecPerBlock));
    offset += spec.group1DataCw;
  }
  for (let b = 0; b < spec.group2Blocks; b += 1) {
    const block = dataCodewords.slice(offset, offset + spec.group2DataCw);
    dataBlocks.push(block);
    ecBlocks.push(computeRsRemainder(block, spec.ecPerBlock));
    offset += spec.group2DataCw;
  }

  const interleaved: number[] = [];
  const maxDataLen = Math.max(spec.group1DataCw, spec.group2DataCw);
  for (let i = 0; i < maxDataLen; i += 1) {
    for (const block of dataBlocks) {
      if (i < block.length) {
        interleaved.push(block[i]!);
      }
    }
  }
  for (let i = 0; i < spec.ecPerBlock; i += 1) {
    for (const block of ecBlocks) {
      interleaved.push(block[i]!);
    }
  }

  const bits: boolean[] = [];
  for (const byte of interleaved) {
    for (let shift = 7; shift >= 0; shift -= 1) {
      bits.push(((byte >>> shift) & 1) === 1);
    }
  }
  return bits;
}

function bchBitLength(value: number): number {
  let len = 0;
  let current = value;
  while (current !== 0) {
    len += 1;
    current >>>= 1;
  }
  return len;
}

function computeFormatBitsM(mask: number): number {
  // Error correction level M indicator = 0b00
  const data = mask & 0b111;
  const generator = 0x537;
  let remainder = data << 10;
  while (bchBitLength(remainder) >= 11) {
    remainder ^= generator << (bchBitLength(remainder) - 11);
  }
  return ((data << 10) | remainder) ^ 0x5412;
}

function computeVersionBits(version: number): number {
  const generator = 0x1f25;
  let remainder = version << 12;
  while (bchBitLength(remainder) >= 13) {
    remainder ^= generator << (bchBitLength(remainder) - 13);
  }
  return (version << 12) | remainder;
}

function createGrid<T>(size: number, initial: T): T[][] {
  return Array.from({ length: size }, () => Array.from({ length: size }, () => initial));
}

function placeFunctionPatterns(version: number): {
  modules: boolean[][];
  reserved: boolean[][];
} {
  const size = version * 4 + 17;
  const modules = createGrid(size, false);
  const reserved = createGrid(size, false);

  const setFunction = (r: number, c: number, dark: boolean): void => {
    if (r >= 0 && r < size && c >= 0 && c < size) {
      modules[r]![c] = dark;
      reserved[r]![c] = true;
    }
  };

  // Three 7x7 Finder patterns + 1-module white separators
  const finderOrigins: ReadonlyArray<readonly [number, number]> = [
    [0, 0],
    [0, size - 7],
    [size - 7, 0],
  ];
  for (const [top, left] of finderOrigins) {
    for (let dr = -1; dr <= 7; dr += 1) {
      for (let dc = -1; dc <= 7; dc += 1) {
        const r = top + dr;
        const c = left + dc;
        if (r < 0 || r >= size || c < 0 || c >= size) {
          continue;
        }
        if (dr === -1 || dr === 7 || dc === -1 || dc === 7) {
          setFunction(r, c, false);
        } else {
          const dist = Math.max(Math.abs(dr - 3), Math.abs(dc - 3));
          setFunction(r, c, dist !== 2);
        }
      }
    }
  }

  // Alignment patterns (Versions 2..10)
  const centers = ALIGNMENT_CENTERS[version - 1]!;
  for (const cr of centers) {
    for (const cc of centers) {
      const overlapsFinder =
        (cr <= 8 && cc <= 8) || (cr <= 8 && cc >= size - 9) || (cr >= size - 9 && cc <= 8);
      if (overlapsFinder) {
        continue;
      }
      for (let dr = -2; dr <= 2; dr += 1) {
        for (let dc = -2; dc <= 2; dc += 1) {
          const dist = Math.max(Math.abs(dr), Math.abs(dc));
          setFunction(cr + dr, cc + dc, dist !== 1);
        }
      }
    }
  }

  // Timing patterns along row 6 and column 6
  for (let i = 8; i <= size - 9; i += 1) {
    const dark = i % 2 === 0;
    if (!reserved[6]![i]) {
      setFunction(6, i, dark);
    }
    if (!reserved[i]![6]) {
      setFunction(i, 6, dark);
    }
  }

  // Reserve Format Information areas and set mandatory dark module
  for (let i = 0; i <= 8; i += 1) {
    if (i !== 6) {
      reserved[8]![i] = true;
      reserved[i]![8] = true;
    }
  }
  for (let i = size - 8; i < size; i += 1) {
    reserved[8]![i] = true;
    reserved[i]![8] = true;
  }
  setFunction(4 * version + 9, 8, true);

  // Version Information (Versions 7..10)
  if (version >= 7) {
    const versionBits = computeVersionBits(version);
    for (let i = 0; i < 18; i += 1) {
      const dark = ((versionBits >>> i) & 1) === 1;
      const major = Math.floor(i / 3);
      const minor = size - 11 + (i % 3);
      setFunction(minor, major, dark);
      setFunction(major, minor, dark);
    }
  }

  return { modules, reserved };
}

function placeDataBits(
  modules: boolean[][],
  reserved: readonly (readonly boolean[])[],
  bits: readonly boolean[],
): void {
  const size = modules.length;
  let bitIndex = 0;
  let upward = true;

  for (let col = size - 1; col >= 1; col -= 2) {
    if (col === 6) {
      col -= 1;
    }
    for (let step = 0; step < size; step += 1) {
      const row = upward ? size - 1 - step : step;
      for (const c of [col, col - 1]) {
        if (!reserved[row]![c]) {
          modules[row]![c] = bitIndex < bits.length ? bits[bitIndex]! : false;
          bitIndex += 1;
        }
      }
    }
    upward = !upward;
  }
}

function matchesMask(mask: number, r: number, c: number): boolean {
  switch (mask) {
    case 0:
      return (r + c) % 2 === 0;
    case 1:
      return r % 2 === 0;
    case 2:
      return c % 3 === 0;
    case 3:
      return (r + c) % 3 === 0;
    case 4:
      return (Math.floor(r / 2) + Math.floor(c / 3)) % 2 === 0;
    case 5:
      return ((r * c) % 2) + ((r * c) % 3) === 0;
    case 6:
      return (((r * c) % 2) + ((r * c) % 3)) % 2 === 0;
    case 7:
      return (((r + c) % 2) + ((r * c) % 3)) % 2 === 0;
    default:
      return false;
  }
}

function writeFormatInfo(modules: boolean[][], mask: number): void {
  const size = modules.length;
  const formatBits = computeFormatBitsM(mask);

  const bitAt = (index: number): boolean => ((formatBits >>> index) & 1) === 1;

  const topLeftRowCoords = [0, 1, 2, 3, 4, 5, 7, 8];
  for (let idx = 0; idx < topLeftRowCoords.length; idx += 1) {
    modules[8]![topLeftRowCoords[idx]!] = bitAt(14 - idx);
  }
  const topLeftColCoords = [7, 5, 4, 3, 2, 1, 0];
  for (let idx = 0; idx < topLeftColCoords.length; idx += 1) {
    modules[topLeftColCoords[idx]!]![8] = bitAt(6 - idx);
  }

  for (let idx = 0; idx < 7; idx += 1) {
    modules[size - 1 - idx]![8] = bitAt(14 - idx);
  }
  for (let idx = 0; idx < 8; idx += 1) {
    modules[8]![size - 8 + idx] = bitAt(7 - idx);
  }
}

function evaluatePenalty(modules: readonly (readonly boolean[])[]): number {
  const size = modules.length;
  let penalty = 0;

  // Rule 1: 5+ consecutive same-color modules horizontally and vertically
  for (let r = 0; r < size; r += 1) {
    let runColor = modules[r]![0]!;
    let runLen = 1;
    for (let c = 1; c < size; c += 1) {
      if (modules[r]![c] === runColor) {
        runLen += 1;
      } else {
        if (runLen >= 5) {
          penalty += 3 + (runLen - 5);
        }
        runColor = modules[r]![c]!;
        runLen = 1;
      }
    }
    if (runLen >= 5) {
      penalty += 3 + (runLen - 5);
    }
  }
  for (let c = 0; c < size; c += 1) {
    let runColor = modules[0]![c]!;
    let runLen = 1;
    for (let r = 1; r < size; r += 1) {
      if (modules[r]![c] === runColor) {
        runLen += 1;
      } else {
        if (runLen >= 5) {
          penalty += 3 + (runLen - 5);
        }
        runColor = modules[r]![c]!;
        runLen = 1;
      }
    }
    if (runLen >= 5) {
      penalty += 3 + (runLen - 5);
    }
  }

  // Rule 2: 2x2 blocks of same color
  for (let r = 0; r < size - 1; r += 1) {
    for (let c = 0; c < size - 1; c += 1) {
      const color = modules[r]![c]!;
      if (
        modules[r]![c + 1] === color &&
        modules[r + 1]![c] === color &&
        modules[r + 1]![c + 1] === color
      ) {
        penalty += 3;
      }
    }
  }

  // Rule 3: 1:1:3:1:1 finder-like patterns preceded or followed by 4 light modules
  const isPattern = (read: (idx: number) => boolean, start: number): boolean =>
    read(start) &&
    !read(start + 1) &&
    read(start + 2) &&
    read(start + 3) &&
    read(start + 4) &&
    !read(start + 5) &&
    read(start + 6);

  const hasFourLight = (read: (idx: number) => boolean, start: number): boolean =>
    !read(start) && !read(start + 1) && !read(start + 2) && !read(start + 3);

  for (let i = 0; i < size; i += 1) {
    const readRow = (c: number) => modules[i]![c]!;
    const readCol = (r: number) => modules[r]![i]!;
    for (let start = 0; start <= size - 11; start += 1) {
      if (
        (hasFourLight(readRow, start) && isPattern(readRow, start + 4)) ||
        (isPattern(readRow, start) && hasFourLight(readRow, start + 7))
      ) {
        penalty += 40;
      }
      if (
        (hasFourLight(readCol, start) && isPattern(readCol, start + 4)) ||
        (isPattern(readCol, start) && hasFourLight(readCol, start + 7))
      ) {
        penalty += 40;
      }
    }
  }

  // Rule 4: Proportion of dark modules relative to 50%
  let darkCount = 0;
  for (let r = 0; r < size; r += 1) {
    for (let c = 0; c < size; c += 1) {
      if (modules[r]![c]) {
        darkCount += 1;
      }
    }
  }
  const percent = Math.floor((darkCount * 100) / (size * size));
  const prevMultiple = Math.floor(percent / 5) * 5;
  const nextMultiple = prevMultiple + 5;
  penalty += Math.min(Math.abs(prevMultiple - 50) / 5, Math.abs(nextMultiple - 50) / 5) * 10;

  return penalty;
}

/** Encodes a non-empty UTF-8 string into an ISO/IEC 18004 Version 1..10 Level M QR matrix. */
export function encodeQrMatrix(text: string): QrMatrix {
  if (typeof text !== "string" || text.length === 0) {
    throw new Error("QR payload must be a non-empty string.");
  }

  const bytes = new TextEncoder().encode(text);
  const version = selectVersion(bytes.length);
  const dataCodewords = encodeDataCodewords(bytes, version);
  const bitStream = buildFinalBitStream(dataCodewords, version);

  const { modules: baseModules, reserved } = placeFunctionPatterns(version);
  placeDataBits(baseModules, reserved, bitStream);

  const size = baseModules.length;
  let bestModules: boolean[][] | undefined;
  let bestPenalty = Number.POSITIVE_INFINITY;

  for (let mask = 0; mask < 8; mask += 1) {
    const candidate = baseModules.map((row, r) =>
      row.map((cell, c) => (!reserved[r]![c] && matchesMask(mask, r, c) ? !cell : cell)),
    );
    writeFormatInfo(candidate, mask);
    const penalty = evaluatePenalty(candidate);
    if (penalty < bestPenalty) {
      bestPenalty = penalty;
      bestModules = candidate;
    }
  }

  return {
    version,
    size,
    modules: bestModules!,
  };
}

/** Renders an SVG path and viewBox geometry with configurable quiet zone (default 4 modules). */
export function renderQrSvg(text: string, options?: { quietZone?: number }): QrSvgGeometry {
  const quietZone = options?.quietZone ?? 4;
  if (!Number.isInteger(quietZone) || quietZone < 0) {
    throw new Error(`Invalid QR quietZone: ${String(options?.quietZone)}`);
  }

  const matrix = encodeQrMatrix(text);
  const totalSize = matrix.size + quietZone * 2;
  const commands: string[] = [];

  for (let r = 0; r < matrix.size; r += 1) {
    let c = 0;
    while (c < matrix.size) {
      if (!matrix.modules[r]![c]) {
        c += 1;
        continue;
      }
      const start = c;
      while (c < matrix.size && matrix.modules[r]![c]) {
        c += 1;
      }
      const runWidth = c - start;
      commands.push(`M${start + quietZone} ${r + quietZone}h${runWidth}v1h-${runWidth}z`);
    }
  }

  return {
    version: matrix.version,
    size: matrix.size,
    quietZone,
    viewBox: `0 0 ${totalSize} ${totalSize}`,
    pathData: commands.join(""),
  };
}
