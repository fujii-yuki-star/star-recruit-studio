import { describe, expect, it } from "vitest";
import {
  addMarkerOp,
  beatsToMarkersOp,
  canBeatsToMarkers,
  editMarkerOp,
  moveMarkerOp,
  removeMarkerOp,
} from "./markers";
import type { Composition, Layer, Marker } from "./types";

const comp = {
  id: "C",
  durationFrames: 100,
  layers: [],
  markers: [],
} as unknown as Composition;
const m: Marker = { id: "M", frame: 10, kind: "beat" };
const layer = (extra: Partial<Layer>): Layer =>
  ({
    id: "L",
    name: "曲",
    type: "audio",
    enabled: true,
    locked: false,
    inFrame: 0,
    outFrame: 10,
    startFrame: 0,
    ...extra,
  }) as Layer;

describe("マーカーの画面の純粋な関数（MV-0021 決定2）", () => {
  it("打つ＝今の時刻に自由のマーカー", () => {
    expect(addMarkerOp(comp, 42)).toEqual({
      op: "addMarker",
      compositionId: "C",
      frame: 42,
      kind: "free",
    });
  });

  it("動かす＝丸めて範囲の中へ・同じ所なら何もしない", () => {
    expect(moveMarkerOp(comp, m, 20.4)).toEqual({
      op: "updateMarker",
      markerId: "M",
      patch: { frame: 20 },
    });
    expect(moveMarkerOp(comp, m, -5)).toEqual({
      op: "updateMarker",
      markerId: "M",
      patch: { frame: 0 },
    });
    expect(moveMarkerOp(comp, m, 500)).toEqual({
      op: "updateMarker",
      markerId: "M",
      patch: { frame: 99 },
    });
    expect(moveMarkerOp(comp, m, 10.2)).toBeNull();
  });

  it("名前と種類を直す＝変わった所だけ・空の名前は消す・変わらなければ何もしない", () => {
    expect(editMarkerOp(m, " サビ ", "section")).toEqual({
      op: "updateMarker",
      markerId: "M",
      patch: { label: "サビ", kind: "section" },
    });
    expect(editMarkerOp({ ...m, label: "A" }, "", "beat")).toEqual({
      op: "updateMarker",
      markerId: "M",
      patch: { label: null },
    });
    expect(editMarkerOp({ ...m, label: "A" }, "A", "beat")).toBeNull();
    expect(editMarkerOp(m, "", "beat")).toBeNull();
  });

  it("消す", () => {
    expect(removeMarkerOp(m)).toEqual({
      op: "removeMarkers",
      markerIds: ["M"],
    });
  });

  it("拍をマーカーに＝音の素材を指す音・映像のレイヤーだけ", () => {
    expect(canBeatsToMarkers(layer({ assetId: "A" }))).toBe(true);
    expect(canBeatsToMarkers(layer({ type: "video", assetId: "A" }))).toBe(
      true,
    );
    expect(canBeatsToMarkers(layer({}))).toBe(false);
    expect(canBeatsToMarkers(layer({ type: "image", assetId: "A" }))).toBe(
      false,
    );
    expect(canBeatsToMarkers(null)).toBe(false);
    expect(beatsToMarkersOp(layer({ assetId: "A" }))).toEqual({
      op: "beatsToMarkers",
      layerId: "L",
    });
    expect(beatsToMarkersOp(layer({}))).toBeNull();
  });
});
