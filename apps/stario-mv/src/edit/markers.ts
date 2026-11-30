// マーカー（MV-0021・γ0.3 ②）の画面の純粋な関数＝打つ・動かす・直す・消す・拍をマーカーに。
// ⚠️ 書くのは取引（`addMarker`・`updateMarker`・`removeMarkers`・`beatsToMarkers`）＝外部 AI と同じ道。
import type { Composition, Layer, Marker, MarkerKind, Op } from "./types";

/** 種類の呼び名（AE の色分けに当たる＝画面の色は CSS の `kind-*`）。 */
export const MARKER_KIND_LABEL: Record<MarkerKind, string> = {
  beat: "拍",
  bar: "小節",
  section: "区切り",
  free: "自由",
};

/** 今の時刻にマーカーを打つ（種類は「自由」＝AE と同じ）。 */
export function addMarkerOp(comp: Composition, frame: number): Op {
  return { op: "addMarker", compositionId: comp.id, frame, kind: "free" };
}

/** マーカーを動かす（同じ所なら null）。範囲の外へは出さない。 */
export function moveMarkerOp(
  comp: Composition,
  m: Marker,
  frame: number,
): Op | null {
  const f = Math.max(0, Math.min(comp.durationFrames - 1, Math.round(frame)));
  return f === m.frame
    ? null
    : { op: "updateMarker", markerId: m.id, patch: { frame: f } };
}

/** 名前と種類を直す（変わらなければ null・名前を空にすると消す）。 */
export function editMarkerOp(
  m: Marker,
  label: string,
  kind: MarkerKind,
): Op | null {
  const l = label.trim();
  const patch: Record<string, unknown> = {};
  if (l !== (m.label ?? "")) patch.label = l === "" ? null : l;
  if (kind !== m.kind) patch.kind = kind;
  return Object.keys(patch).length === 0
    ? null
    : { op: "updateMarker", markerId: m.id, patch };
}

/** マーカーを消す。 */
export function removeMarkerOp(m: Marker): Op {
  return { op: "removeMarkers", markerIds: [m.id] };
}

/** 拍をマーカーにできるレイヤーか（音の素材を指す音・映像）。 */
export function canBeatsToMarkers(l: Layer | null | undefined): boolean {
  return !!l && (l.type === "audio" || l.type === "video") && !!l.assetId;
}

/** 選んだ音のレイヤーの拍・小節・区切りの候補をマーカーに（MV-0021 決定1＝今の拍・小節は置き換える）。 */
export function beatsToMarkersOp(l: Layer): Op | null {
  return canBeatsToMarkers(l) ? { op: "beatsToMarkers", layerId: l.id } : null;
}
