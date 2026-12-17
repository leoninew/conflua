import { describe, expect, it } from "vitest";

import { encodeQrMatrix, renderQrSvg } from "@/utils/qrCode";

function expectFinderAt(modules: readonly (readonly boolean[])[], top: number, left: number): void {
  for (let dr = 0; dr < 7; dr += 1) {
    for (let dc = 0; dc < 7; dc += 1) {
      const dist = Math.max(Math.abs(dr - 3), Math.abs(dc - 3));
      expect(modules[top + dr]![left + dc]).toBe(dist !== 2);
    }
  }
}

function readFormatBits(modules: readonly (readonly boolean[])[]): {
  copyA: number;
  copyB: number;
} {
  const size = modules.length;
  const topLeftCols = [0, 1, 2, 3, 4, 5, 7, 8];
  const topLeftRows = [7, 5, 4, 3, 2, 1, 0];

  let copyA = 0;
  for (const col of topLeftCols) {
    copyA = (copyA << 1) | (modules[8]![col] ? 1 : 0);
  }
  for (const row of topLeftRows) {
    copyA = (copyA << 1) | (modules[row]![8] ? 1 : 0);
  }

  let copyB = 0;
  for (let i = 0; i < 7; i += 1) {
    copyB = (copyB << 1) | (modules[size - 1 - i]![8] ? 1 : 0);
  }
  for (let i = 0; i < 8; i += 1) {
    copyB = (copyB << 1) | (modules[8]![size - 8 + i] ? 1 : 0);
  }

  return { copyA, copyB };
}

function bchSyndrome(bits: number, generator: number, generatorDegree: number): number {
  let rem = bits;
  for (let shift = 14 - generatorDegree; shift >= 0; shift -= 1) {
    if ((rem >>> (shift + generatorDegree)) & 1) {
      rem ^= generator << shift;
    }
  }
  return rem;
}

describe("qrCode ISO/IEC 18004 Byte Level M encoder", () => {
  it("selects versions 1..10 at exact byte boundaries and enforces capacity limits", () => {
    const expectedCapacities: ReadonlyArray<readonly [number, number]> = [
      [14, 1],
      [26, 2],
      [42, 3],
      [62, 4],
      [84, 5],
      [106, 6],
      [122, 7],
      [152, 8],
      [180, 9],
      [213, 10],
    ];

    for (const [byteLen, version] of expectedCapacities) {
      const matrix = encodeQrMatrix("a".repeat(byteLen));
      expect(matrix.version).toBe(version);
      expect(matrix.size).toBe(version * 4 + 17);
    }

    expect(() => encodeQrMatrix("")).toThrow(/non-empty/i);
    expect(() => encodeQrMatrix("a".repeat(214))).toThrow(/Version 10/i);
    // Multi-byte UTF-8 respects byte count, not JS string length
    expect(() => encodeQrMatrix("中".repeat(72))).toThrow(/Version 10/i);
  });

  it("places valid finder, timing, dark module, alignment, format BCH, and version BCH patterns", () => {
    for (const text of [
      "http://192.168.1.20:9082",
      "https://conflua.preflite.cn/remote/pair?device=work-pc-01",
      `https://gate.example.com/remote/pair?device=${"x".repeat(120)}`,
    ]) {
      const { version, size, modules } = encodeQrMatrix(text);
      expect(modules).toHaveLength(size);
      for (const row of modules) {
        expect(row).toHaveLength(size);
      }

      // Finder patterns + separators
      expectFinderAt(modules, 0, 0);
      expectFinderAt(modules, 0, size - 7);
      expectFinderAt(modules, size - 7, 0);
      for (let i = 0; i < 8; i += 1) {
        expect(modules[7]![i]).toBe(false);
        expect(modules[i]![7]).toBe(false);
        expect(modules[7]![size - 8 + i]).toBe(false);
        expect(modules[i]![size - 8]).toBe(false);
        expect(modules[size - 8]![i]).toBe(false);
        expect(modules[size - 8 + i]![7]).toBe(false);
      }

      // Timing patterns
      for (let i = 8; i <= size - 9; i += 1) {
        expect(modules[6]![i]).toBe(i % 2 === 0);
        expect(modules[i]![6]).toBe(i % 2 === 0);
      }

      // Mandatory dark module
      expect(modules[4 * version + 9]![8]).toBe(true);

      // Both Format Information copies match, pass BCH(15, 5), and indicate Level M (0b00)
      const { copyA, copyB } = readFormatBits(modules);
      expect(copyA).toBe(copyB);
      const unmaskedFormat = copyA ^ 0x5412;
      expect(bchSyndrome(unmaskedFormat, 0x537, 10)).toBe(0);
      const ecLevelBits = (unmaskedFormat >>> 13) & 0b11;
      expect(ecLevelBits).toBe(0b00);

      // V7..V10 Version Information copies match symmetrically
      if (version >= 7) {
        let verBottomLeft = 0;
        let verTopRight = 0;
        for (let i = 17; i >= 0; i -= 1) {
          const major = Math.floor(i / 3);
          const minor = size - 11 + (i % 3);
          verBottomLeft = (verBottomLeft << 1) | (modules[minor]![major] ? 1 : 0);
          verTopRight = (verTopRight << 1) | (modules[major]![minor] ? 1 : 0);
        }
        expect(verBottomLeft).toBe(verTopRight);
        expect(verBottomLeft >>> 12).toBe(version);
      }
    }

    // Spot-check V2 and V10 alignment centers
    const v2 = encodeQrMatrix("a".repeat(26));
    expect(v2.modules[18]![18]).toBe(true);
    expect(v2.modules[17]![18]).toBe(false);
    expect(v2.modules[16]![18]).toBe(true);

    const v10 = encodeQrMatrix("a".repeat(213));
    expect(v10.modules[28]![50]).toBe(true);
    expect(v10.modules[50]![50]).toBe(true);
  });

  it("renders single-path SVG geometry with quietZone=4 by default and rejects bad quietZone", () => {
    const svg = renderQrSvg("http://192.168.1.10:9082");
    expect(svg.quietZone).toBe(4);
    expect(svg.viewBox).toBe(`0 0 ${svg.size + 8} ${svg.size + 8}`);
    expect(svg.pathData.startsWith("M")).toBe(true);
    expect(svg.pathData).toContain("h");
    expect(svg.pathData).toContain("v1h-");

    const custom = renderQrSvg("http://192.168.1.10:9082", { quietZone: 2 });
    expect(custom.viewBox).toBe(`0 0 ${custom.size + 4} ${custom.size + 4}`);

    expect(() => renderQrSvg("http://192.168.1.10:9082", { quietZone: -1 })).toThrow(/quietZone/i);
  });
});
