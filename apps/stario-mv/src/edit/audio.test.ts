import { describe, expect, it } from "vitest";
import { FADE_SEC, fadeOp, fpsOf, normalizeOp } from "./audio";
import {
  animAt,
  propDefsFor,
  setValueOp,
  toggleStopwatchOp,
  VOLUME_DEF,
} from "./props";
import { propRowsFor } from "./keyframes";
import type { Layer } from "./types";

const layer = (extra: Partial<Layer>): Layer =>
  ({
    id: "L",
    name: "曲",
    type: "audio",
    enabled: true,
    locked: false,
    inFrame: 10,
    outFrame: 100,
    startFrame: 0,
    transform: {},
    ...extra,
  }) as unknown as Layer;

describe("音量の画面の純粋な関数（MV-0022 決定5）", () => {
  it("フェード＝1 秒（fps で）・見える範囲を超えない・音を持たない／錠は null", () => {
    expect(FADE_SEC).toBe(1);
    expect(fadeOp(layer({}), "in", 30)).toEqual({
      op: "fadeAudio",
      layerId: "L",
      inFrames: 30,
    });
    expect(fadeOp(layer({}), "out", 24)).toEqual({
      op: "fadeAudio",
      layerId: "L",
      outFrames: 24,
    });
    expect(fadeOp(layer({}), "in", 29.97)).toMatchObject({ inFrames: 30 });
    expect(fadeOp(layer({ outFrame: 30 }), "in", 30)).toMatchObject({
      inFrames: 20,
    });
    expect(fadeOp(layer({ type: "video" }), "in", 30)).not.toBeNull();
    expect(fadeOp(layer({ type: "precomp" }), "out", 30)).not.toBeNull();
    expect(fadeOp(layer({ type: "image" }), "in", 30)).toBeNull();
    expect(fadeOp(layer({ locked: true }), "in", 30)).toBeNull();
    expect(fadeOp(null, "in", 30)).toBeNull();
  });

  it("そろえる＝音を持つレイヤーだけ・錠は null", () => {
    expect(normalizeOp(layer({}))).toEqual({
      op: "normalizeLoudness",
      layerId: "L",
    });
    expect(normalizeOp(layer({ type: "solid" }))).toBeNull();
    expect(normalizeOp(layer({ locked: true }))).toBeNull();
    expect(normalizeOp(undefined)).toBeNull();
  });

  it("fps", () => {
    expect(fpsOf({ fps: { num: 30000, den: 1001 } })).toBeCloseTo(29.97, 2);
    expect(fpsOf(null)).toBe(30);
  });

  it("音量の値＝音を持つレイヤーだけ・書かれていなければ 0 dB・書くときに消音の欄も足す", () => {
    expect(propDefsFor(layer({})).at(-1)).toBe(VOLUME_DEF);
    expect(propDefsFor(layer({ type: "video" }))).toContain(VOLUME_DEF);
    expect(propDefsFor(layer({ type: "solid" }))).not.toContain(VOLUME_DEF);
    expect(propDefsFor(layer({ type: "image" }))).not.toContain(VOLUME_DEF);
    expect(animAt(layer({}), "/audio/volumeDb")).toEqual({ value: 0 });
    expect(animAt(layer({ type: "solid" }), "/audio/volumeDb")).toBeUndefined();
    expect(propRowsFor(layer({}), "all")).toContain("/audio/volumeDb");
    // 音の欄が無い＝消音の欄も足す
    expect(setValueOp(layer({}), "/audio/volumeDb", 0, -6).patch).toEqual({
      audio: { volumeDb: { value: -6 }, muted: false },
    });
    expect(
      toggleStopwatchOp(layer({}), "/audio/volumeDb", 12, 0).patch,
    ).toEqual({
      audio: {
        volumeDb: {
          value: null,
          keyframes: [{ frame: 12, value: 0, interpolation: "linear" }],
        },
        muted: false,
      },
    });
    // 音の欄がある＝消音はそのまま（触らない）
    const withAudio = layer({
      audio: { volumeDb: { value: -3 }, muted: true },
    });
    expect(animAt(withAudio, "/audio/volumeDb")).toEqual({ value: -3 });
    expect(setValueOp(withAudio, "/audio/volumeDb", 0, -6).patch).toEqual({
      audio: { volumeDb: { value: -6 } },
    });
  });
});
