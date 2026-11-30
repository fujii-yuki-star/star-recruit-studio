import { describe, expect, it } from "vitest";
import type { PresetInfo } from "./api";
import {
  applyPresetOps,
  filterPresets,
  presetSource,
  presetSummary,
} from "./presets";
import type { Composition, Layer } from "./types";

const info = (
  name: string,
  description: string | null,
  paths: string[] = ["/transform/opacity"],
): PresetInfo => ({
  name,
  description,
  builtin: true,
  durationSec: 0.5,
  properties: paths.map((path) => ({
    path,
    relative: false,
    kind: "keyframes",
  })),
});

const layer = (id: string, transform: Record<string, unknown>): Layer =>
  ({
    id,
    name: `名前${id}`,
    type: "solid",
    enabled: true,
    locked: false,
    inFrame: 0,
    outFrame: 100,
    startFrame: 0,
    transform: {
      anchor: { value: [0, 0] },
      position: { value: [0, 0] },
      scale: { value: [1, 1] },
      rotation: { value: 0 },
      opacity: { value: 1 },
      ...transform,
    },
  }) as unknown as Layer;

const moving = layer("A", {
  position: {
    keyframes: [
      { frame: 0, value: [0, 0], interpolation: "linear" },
      { frame: 10, value: [9, 0], interpolation: "linear" },
    ],
  },
  opacity: { expression: { language: "js", source: "1" } },
});
const still = layer("B", {});
const comp = {
  id: "c",
  layers: [still, moving],
  fps: { num: 30, den: 1 },
} as unknown as Composition;

describe("動きのプリセットの画面の純粋な関数（MV-0017 ⑧-2）", () => {
  it("言葉で絞る＝名前と説明・大文字小文字を問わない・空なら全部", () => {
    const list = [
      info("フェードイン", "透明から"),
      info("Pop", null),
      info("ゆれる", "左右に小さく"),
    ];
    expect(filterPresets(list, "").map((p) => p.name)).toEqual([
      "フェードイン",
      "Pop",
      "ゆれる",
    ]);
    expect(filterPresets(list, " pop ").map((p) => p.name)).toEqual(["Pop"]);
    expect(filterPresets(list, "左右").map((p) => p.name)).toEqual(["ゆれる"]);
    expect(filterPresets(list, "無い")).toEqual([]);
  });

  it("保存する値＝選んだキーの値だけ（重ねない）・キーが無ければ選んだレイヤーの動いている値（キーと式）", () => {
    expect(
      presetSource(
        comp,
        [
          { layerId: "A", path: "/transform/position", frame: 0 },
          { layerId: "A", path: "/transform/position", frame: 10 },
        ],
        new Set(),
      ),
    ).toEqual({ layerId: "A", paths: ["/transform/position"] });
    expect(presetSource(comp, [], new Set(["A"]))).toEqual({
      layerId: "A",
      paths: ["/transform/position", "/transform/opacity"],
    });
  });

  it("保存できない＝キーが2つのレイヤー・レイヤーを選んでいない／2つ・動きが無い", () => {
    const two = presetSource(
      comp,
      [
        { layerId: "A", path: "/transform/position", frame: 0 },
        { layerId: "B", path: "/transform/position", frame: 0 },
      ],
      new Set(),
    );
    expect("error" in two && two.error).toContain("1つのレイヤー");
    const none = presetSource(comp, [], new Set());
    expect("error" in none && none.error).toContain("1つ選んで");
    const both = presetSource(comp, [], new Set(["A", "B"]));
    expect("error" in both && both.error).toContain("1つ選んで");
    const flat = presetSource(comp, [], new Set(["B"]));
    expect("error" in flat && flat.error).toContain(
      "動き（キーフレームか式）がありません",
    );
  });

  it("当てる取引＝選んだレイヤーを重なりの順に・今の時刻・選んでいなければ空", () => {
    expect(applyPresetOps(comp, new Set(["A", "B"]), "ゆれる", 42)).toEqual([
      {
        op: "applyPreset",
        layerIds: ["B", "A"],
        preset: "ゆれる",
        atFrame: 42,
      },
    ]);
    expect(applyPresetOps(comp, new Set(["X"]), "ゆれる", 0)).toEqual([]);
  });

  it("一覧に添える文＝長さ（余計な 0 を付けない）と中の値の呼び名", () => {
    expect(
      presetSummary(
        info("a", null, ["/transform/position", "/transform/opacity"]),
      ),
    ).toBe("0.5 秒・位置・不透明度");
    expect(
      presetSummary({
        ...info("b", null, ["/transform/scale"]),
        durationSec: 1,
      }),
    ).toBe("1 秒・大きさ");
    expect(
      presetSummary({ ...info("c", null, ["/text/size"]), durationSec: 0.35 }),
    ).toBe("0.35 秒・size");
  });
});
