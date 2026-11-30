import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  moveOps,
  parentCandidates,
  rangeSelect,
  renameOp,
  reorderOps,
  setParentOp,
  toggle3dOp,
  toggleOp,
  trimInOps,
  trimOutOps,
  withTrial,
} from "./layerOps";
import {
  fitPxPerFrame,
  frameToX,
  snapOffset,
  snapTargets,
  xToFrame,
  zoomed,
} from "./timelineMath";
import {
  MARKER_KIND_LABEL,
  editMarkerOp,
  moveMarkerOp,
  removeMarkerOp,
} from "./markers";
import type { MarkerKind } from "./types";
import { keyFramesOf } from "./props";
import {
  clickKey,
  keyId,
  keysAt,
  liveKeys,
  moveKeysOps,
  movedKeyIds,
  pathLabel,
  toLinearOps,
  propRowsFor,
  type KeyPath,
  type KeyRef,
  type Reveal,
} from "./keyframes";
import type { Composition, Layer, Op } from "./types";
import { GraphView, type GraphMode } from "./GraphView";

/** 行の高さ・名前の列の幅・目盛りの高さ（画素）。 */
export const ROW_H = 26;
export const NAME_W = 240;
export const RULER_H = 24;
/** 帯の端を掴める幅（画素）。 */
export const EDGE_PX = 6;
/** 見えている行の上下に余分に描く行の数。 */
const OVERSCAN = 6;

export interface TimelineProps {
  comp: Composition;
  playhead: number;
  selected: ReadonlySet<string>;
  /** 範囲選択の基点（最後に1つだけ選んだもの）。 */
  anchor: string | null;
  snapping: boolean;
  onSelect: (ids: string[], anchor: string | null) => void;
  onSeek: (frame: number) => void;
  /** 掴んで動かしている途中（保存しない）。`null` でやめる。 */
  onTrial: (ops: Op[] | null) => void;
  /** 離した・確定した＝1つの取引。反映できたかを返す（断られたら帯を元に戻す）。 */
  onCommit: (ops: Op[]) => Promise<boolean> | void;
  /** 入れ子の帯をダブルクリック＝その中を開く（MV-0011 決定5）。 */
  onOpenNested?: (compositionId: string) => void;
  /** 素材の一覧から運んでいる途中か（MV-0008 決定4＝タイムラインへ落とすと、落とした時刻から置く）。 */
  assetDragging?: boolean;
  /** 素材を落とした時刻。 */
  onDropAsset?: (frame: number) => void;
  /** 開いているレイヤーと開き方（MV-0014 決定1＝▸は全部・`U` はキーのある値だけ）。 */
  revealed?: ReadonlyMap<string, Reveal>;
  /** ▸を押した（開く・閉じる）。 */
  onToggleReveal?: (layerId: string) => void;
  /** 選んだキー（`keyId` の名前・MV-0014 決定2）。 */
  selectedKeys?: ReadonlySet<string>;
  onSelectKeys?: (ids: string[]) => void;
  /** グラフ（MV-0015）＝あれば帯の場所をグラフにする。`target`＝出す値（最後に押した値の行）。 */
  graph?: {
    target: { layerId: string; path: KeyPath } | null;
    mode: GraphMode;
    onMode: (m: GraphMode) => void;
  };
  /** 値の行（名前か◆）を押した＝グラフに出す値。 */
  onGraphTarget?: (t: { layerId: string; path: KeyPath }) => void;
}

/** 行＝レイヤーの行か、開いたレイヤーの値の行（`li`＝レイヤーの並びの番号）。 */
type Row =
  | { kind: "layer"; l: Layer; li: number }
  | { kind: "prop"; l: Layer; li: number; path: KeyPath };

const NO_KEYS: ReadonlySet<string> = new Set();

type Drag =
  | {
      kind: "move" | "in" | "out";
      id: string;
      x0: number;
      moved: boolean;
      ops: Op[];
      /** 選んでいるものの1つを押した＝動かさずに離したら、それだけを選び直す（AE の型）。 */
      narrowOnClick: boolean;
    }
  | {
      kind: "order";
      id: string;
      y0: number;
      from: number;
      fromRow: number;
      to: number;
      moved: boolean;
    }
  | {
      kind: "keys";
      x0: number;
      /** 掴んだキーのフレーム（吸着の基準）。 */
      grab: number;
      keys: KeyRef[];
      delta: number;
      moved: boolean;
      ops: Op[];
      /** 選んでいるキーの1つを素で押した＝動かさずに離したら、それだけを選び直す。 */
      narrowTo: string | null;
    };

/**
 * タイムライン（MV-0008 決定3・4）＝左にレイヤーの名前と切り替え、右に時間の目盛りと帯・今の時刻の線。
 * ⚠️ 帯は見えている行だけ描く（画面の部品＝DOM）。並びは先頭が最前面（上の行）。
 */
export function Timeline(props: TimelineProps): React.JSX.Element {
  const { comp, playhead, selected, anchor, snapping } = props;
  const scroller = useRef<HTMLDivElement>(null);
  const [ppf, setPpf] = useState(1);
  const [view, setView] = useState({ top: 0, height: 400 });
  const [drag, setDrag] = useState<Drag | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  // 離してから読み直しが届くまでの間も、帯を離した位置に描く（元の位置へ一瞬戻らない）。
  // ⚠️ 状態を消すのに effect を使わない＝「どの並びを見ていたときの試しか」を持ち、並びが替われば使わない
  const [settling, setSettling] = useState<{
    base: readonly Layer[];
    ops: Op[];
  } | null>(null);
  const zoomAnchor = useRef<{ frame: number; offset: number } | null>(null);
  const ruler = useRef<HTMLDivElement>(null);
  // 素材を運んでいる間、落とす時刻（線で見せる）
  const [dropAt, setDropAt] = useState<number | null>(null);
  /** 画面の横の位置 → タイムラインの時刻（目盛りの左端が 0）。 */
  const frameAtClientX = (x: number): number => {
    const left = ruler.current?.getBoundingClientRect().left ?? NAME_W;
    return Math.max(0, xToFrame(x - left, ppf));
  };

  // 開いたコンポジションは、欄の幅に全体が収まる大きさで始める
  useLayoutEffect(() => {
    const w = (scroller.current?.clientWidth ?? 0) - NAME_W;
    setPpf(fitPxPerFrame(w, comp.durationFrames));
  }, [comp.id, comp.durationFrames]);

  // Alt＋ホイール＝拡大・縮小（カーソルの下のフレームを動かさない）。⚠️ 受け身でない聞き方でないと既定の動きを止められない
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const onWheel = (e: WheelEvent): void => {
      if (!e.altKey) return;
      e.preventDefault();
      const offset = e.clientX - el.getBoundingClientRect().left - NAME_W;
      setPpf((p) => {
        zoomAnchor.current = { frame: (el.scrollLeft + offset) / p, offset };
        return zoomed(p, e.deltaY);
      });
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);
  useLayoutEffect(() => {
    const el = scroller.current;
    const a = zoomAnchor.current;
    if (el && a) el.scrollLeft = Math.max(0, a.frame * ppf - a.offset);
    zoomAnchor.current = null;
  }, [ppf]);

  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const measure = (): void =>
      setView({ top: el.scrollTop, height: el.clientHeight || 400 });
    measure();
    const ro =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(measure);
    ro?.observe(el);
    return () => ro?.disconnect();
  }, []);

  const layers = comp.layers;
  // 掴んでいる途中は、帯を試しの位置に描く（保存はまだ＝離したら1つの取引）
  const pending =
    drag && drag.kind !== "order" && drag.ops.length > 0
      ? drag.ops
      : settling && settling.base === layers
        ? settling.ops
        : null;
  const shown = pending ? withTrial(layers, pending) : layers;
  // 行＝レイヤーの行＋開いたレイヤーの値の行（MV-0014 決定1）
  const rows: Row[] = [];
  shown.forEach((l, li) => {
    rows.push({ kind: "layer", l, li });
    const how = props.revealed?.get(l.id);
    if (how)
      for (const path of propRowsFor(l, how))
        rows.push({ kind: "prop", l, li, path });
  });
  const selectedKeys = props.selectedKeys ?? NO_KEYS;
  // 掴んで動かしている途中は、選んだキーを動かした先で見せる
  const keySel =
    drag?.kind === "keys" && drag.moved
      ? new Set(movedKeyIds(comp, drag.keys, drag.delta))
      : selectedKeys;
  const first = Math.max(
    0,
    Math.floor((view.top - RULER_H) / ROW_H) - OVERSCAN,
  );
  const last = Math.min(
    rows.length,
    Math.ceil((view.top + view.height) / ROW_H) + OVERSCAN,
  );
  const width = NAME_W + frameToX(comp.durationFrames, ppf) + 40;

  const select = (
    l: Layer,
    e: { ctrlKey: boolean; metaKey: boolean; shiftKey: boolean },
  ): void => {
    if (e.shiftKey && anchor) {
      props.onSelect(rangeSelect(comp, anchor, l.id), anchor);
    } else if (e.ctrlKey || e.metaKey) {
      const next = new Set(selected);
      if (next.has(l.id)) next.delete(l.id);
      else next.add(l.id);
      props.onSelect([...next], l.id);
    } else {
      props.onSelect([l.id], l.id);
    }
  };

  // ── 帯を掴む（ずらす・端を切る） ──
  const startBar = (e: React.PointerEvent, l: Layer): void => {
    if (e.button !== 0) return;
    e.stopPropagation();
    // ⚠️ 選んでいるものの1つを押したときは、押した瞬間に選択を縮めない＝そのまままとめて動かせる（AE の型）
    const plain = !e.shiftKey && !e.ctrlKey && !e.metaKey;
    const narrowOnClick = plain && selected.has(l.id) && selected.size > 1;
    if (!narrowOnClick) select(l, e);
    // ⚠️ 錠は二重に守る＝操作を組み立てる側（layerOps の editable）も錠を除くので、ここを外しても動かない
    //   （変異チェックで「同じ結果」と確かめた・2026-11-27）。ここは掴んだ手応えを出さないための入口。
    if (l.locked) {
      if (narrowOnClick) props.onSelect([l.id], l.id);
      return;
    }
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const x = e.clientX - r.left;
    const kind = x <= EDGE_PX ? "in" : x >= r.width - EDGE_PX ? "out" : "move";
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
    setDrag({
      kind,
      id: l.id,
      x0: e.clientX,
      moved: false,
      ops: [],
      narrowOnClick,
    });
  };

  const barOps = (
    d: Extract<Drag, { kind: "move" | "in" | "out" }>,
    clientX: number,
  ): Op[] => {
    const l = layers.find((x) => x.id === d.id);
    if (!l) return [];
    const df = xToFrame(clientX - d.x0, ppf);
    if (d.kind === "move") {
      // ⚠️ 選んでいるもの全部を同じだけ動かす（掴んだものが選ばれていなければそれだけ）
      const ids = selected.has(l.id) ? selected : new Set([l.id]);
      const snap = snapping
        ? snapOffset(
            [l.inFrame + df, l.outFrame + df],
            snapTargets(comp, playhead, ids),
            ppf,
          )
        : 0;
      return moveOps(comp, ids, df + snap);
    }
    const only = new Set([l.id]);
    const edge = (d.kind === "in" ? l.inFrame : l.outFrame) + df;
    const snapped = snapping
      ? edge + snapOffset([edge], snapTargets(comp, playhead, only), ppf)
      : edge;
    return d.kind === "in"
      ? trimInOps(comp, only, snapped)
      : trimOutOps(comp, only, snapped);
  };

  // ── 名前の列を掴んで上下へ（重なりの順） ──
  const startName = (
    e: React.PointerEvent,
    l: Layer,
    index: number,
    row: number,
  ): void => {
    if (e.button !== 0 || renaming === l.id) return;
    if ((e.target as HTMLElement).closest("button, input")) return;
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
    setDrag({
      kind: "order",
      id: l.id,
      y0: e.clientY,
      from: index,
      fromRow: row,
      to: index,
      moved: false,
    });
  };

  // ── キーを押す・掴んで左右へ（MV-0014 決定2） ──
  const startKey = (
    e: React.PointerEvent,
    l: Layer,
    path: KeyPath,
    frame: number,
  ): void => {
    if (e.button !== 0) return;
    e.stopPropagation();
    const id = keyId({ layerId: l.id, path, frame });
    props.onGraphTarget?.({ layerId: l.id, path });
    // Ctrl を押しながら＝直線に戻す（AE の型・MV-0014 決定3）。選択は Shift で足す・外す
    if (e.ctrlKey || e.metaKey) {
      const ops = toLinearOps(comp, [{ layerId: l.id, path, frame }]);
      if (ops.length > 0) props.onCommit(ops);
      return;
    }
    // ⚠️ Ctrl はここへ来ない（上で直線に戻して抜ける）＝足すのは Shift だけ
    const additive = e.shiftKey;
    const next = clickKey(selectedKeys, id, additive);
    props.onSelectKeys?.(next);
    if (additive || l.locked) return;
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
    setDrag({
      kind: "keys",
      x0: e.clientX,
      grab: frame,
      keys: liveKeys(comp, next),
      delta: 0,
      moved: false,
      ops: [],
      narrowTo: selectedKeys.has(id) && selectedKeys.size > 1 ? id : null,
    });
  };

  const onMove = (e: React.PointerEvent): void => {
    if (props.assetDragging) {
      setDropAt(frameAtClientX(e.clientX));
      return;
    }
    if (!drag) return;
    if (drag.kind === "order") {
      // 行の数で数える（開いた値の行があっても、その下のレイヤーの位置へ）
      const r = Math.max(
        0,
        Math.min(
          rows.length - 1,
          drag.fromRow + Math.round((e.clientY - drag.y0) / ROW_H),
        ),
      );
      const to = rows[r]?.li ?? drag.from;
      if (to !== drag.to || !drag.moved)
        setDrag({ ...drag, to, moved: drag.moved || to !== drag.from });
      return;
    }
    if (drag.kind === "keys") {
      const df = xToFrame(e.clientX - drag.x0, ppf);
      const delta =
        // キーもマーカー（拍の格子）に吸着する（MV-0021 決定4）
        df +
        (snapping
          ? snapOffset(
              [drag.grab + df],
              [playhead, ...comp.markers.map((m) => m.frame)],
              ppf,
            )
          : 0);
      const ops = moveKeysOps(comp, drag.keys, delta);
      if (delta !== drag.delta || !drag.moved) {
        props.onTrial(ops.length > 0 ? ops : null);
        setDrag({ ...drag, delta, ops, moved: true });
      }
      return;
    }
    const ops = barOps(drag, e.clientX);
    if (JSON.stringify(ops) !== JSON.stringify(drag.ops)) {
      props.onTrial(ops.length > 0 ? ops : null);
      setDrag({ ...drag, ops, moved: true });
    }
  };

  const onUp = (e: React.PointerEvent): void => {
    if (props.assetDragging) {
      setDropAt(null);
      props.onDropAsset?.(frameAtClientX(e.clientX));
      return;
    }
    const d = drag;
    setDrag(null);
    if (!d) return;
    if (d.kind === "order") {
      const l = layers.find((x) => x.id === d.id);
      if (!d.moved && l) select(l, e);
      const ops = reorderOps(comp, d.id, d.to);
      if (ops.length > 0) props.onCommit(ops);
      return;
    }
    if (d.kind === "keys") {
      if (d.ops.length > 0) {
        setSettling({ base: layers, ops: d.ops });
        // 選択も動かした先へ付け替える
        props.onSelectKeys?.(movedKeyIds(comp, d.keys, d.delta));
        void Promise.resolve(props.onCommit(d.ops)).then((ok) => {
          if (ok === false) {
            setSettling(null);
            props.onSelectKeys?.(d.keys.map(keyId));
          }
        });
      } else if (d.moved) props.onTrial(null);
      else if (d.narrowTo) props.onSelectKeys?.([d.narrowTo]);
      return;
    }
    if (d.ops.length > 0) {
      setSettling({ base: layers, ops: d.ops });
      // 断られたら（何も変わらない＝並びも替わらない）帯を元の位置へ戻す
      void Promise.resolve(props.onCommit(d.ops)).then((ok) => {
        if (ok === false) setSettling(null);
      });
    } else if (d.moved) props.onTrial(null);
    else if (d.narrowOnClick) props.onSelect([d.id], d.id);
  };

  // ── 目盛りと今の時刻の線（掴んで動かしている間もプレビューが追う） ──
  const seekAt = (e: React.PointerEvent, el: HTMLElement): void => {
    const x = e.clientX - el.getBoundingClientRect().left;
    props.onSeek(
      Math.max(0, Math.min(comp.durationFrames - 1, xToFrame(x, ppf))),
    );
  };
  const [scrubbing, setScrubbing] = useState(false);
  // マーカーを掴んで動かす・名前と種類を直す（MV-0021 決定2）
  const [markerDrag, setMarkerDrag] = useState<{
    id: string;
    x0: number;
    frame0: number;
    frame: number;
  } | null>(null);
  const [editingMarker, setEditingMarker] = useState<string | null>(null);
  const editing = comp.markers.find((m) => m.id === editingMarker) ?? null;

  const head = frameToX(playhead, ppf);
  const ticks = rulerTicks(comp, ppf);

  return (
    <div
      className="timeline"
      ref={scroller}
      data-testid="timeline"
      onScroll={(e) =>
        setView({
          top: e.currentTarget.scrollTop,
          height: e.currentTarget.clientHeight || 400,
        })
      }
      onPointerMove={onMove}
      onPointerUp={onUp}
      onPointerCancel={onUp}
      onPointerLeave={() => setDropAt(null)}
    >
      <div
        className="tl-inner"
        style={{ width, height: RULER_H + rows.length * ROW_H }}
      >
        <div className="tl-ruler-row" style={{ height: RULER_H }}>
          <div className="tl-corner" style={{ width: NAME_W }}>
            {layers.length} レイヤー
          </div>
          <div
            className="tl-ruler"
            ref={ruler}
            data-testid="ruler"
            onPointerDown={(e) => {
              if (e.button !== 0) return;
              (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
              setScrubbing(true);
              seekAt(e, e.currentTarget);
            }}
            onPointerMove={(e) => {
              if (scrubbing) seekAt(e, e.currentTarget);
            }}
            onPointerUp={() => setScrubbing(false)}
          >
            {ticks.map((t) => (
              <span
                key={t.frame}
                className="tl-tick"
                style={{ left: frameToX(t.frame, ppf) }}
              >
                {t.label}
              </span>
            ))}
            {comp.markers.map((m) => {
              const f = markerDrag?.id === m.id ? markerDrag.frame : m.frame;
              return (
                <span
                  key={m.id}
                  role="button"
                  className={`tl-marker kind-${m.kind}`}
                  data-testid={`marker-${m.id}`}
                  aria-label={`${MARKER_KIND_LABEL[m.kind]}のマーカー${m.label ? `「${m.label}」` : ""}（${m.frame}）`}
                  title={`${MARKER_KIND_LABEL[m.kind]}${m.label ? `：${m.label}` : ""}（${m.frame}）＝掴んで動かす・ダブルクリックで名前と種類を直す・Ctrl を押しながら押すと消す`}
                  style={{ left: frameToX(f, ppf) }}
                  onPointerDown={(e) => {
                    e.stopPropagation();
                    if (e.button !== 0) return;
                    if (e.ctrlKey || e.metaKey) {
                      props.onCommit([removeMarkerOp(m)]);
                      return;
                    }
                    (e.currentTarget as HTMLElement).setPointerCapture?.(
                      e.pointerId,
                    );
                    setMarkerDrag({
                      id: m.id,
                      x0: e.clientX,
                      frame0: m.frame,
                      frame: m.frame,
                    });
                  }}
                  onPointerMove={(e) => {
                    if (markerDrag?.id !== m.id) return;
                    const raw =
                      markerDrag.frame0 +
                      xToFrame(e.clientX - markerDrag.x0, ppf);
                    // 吸着（自分以外のマーカー・帯の端・今の時刻）
                    const others = {
                      ...comp,
                      markers: comp.markers.filter((x) => x.id !== m.id),
                    };
                    const next =
                      raw +
                      (snapping
                        ? snapOffset(
                            [raw],
                            snapTargets(others, playhead, new Set()),
                            ppf,
                          )
                        : 0);
                    if (next !== markerDrag.frame)
                      setMarkerDrag({ ...markerDrag, frame: next });
                  }}
                  onPointerUp={() => {
                    const d = markerDrag;
                    setMarkerDrag(null);
                    if (!d || d.id !== m.id) return;
                    const op = moveMarkerOp(comp, m, d.frame);
                    if (op) props.onCommit([op]);
                  }}
                  onDoubleClick={(e) => {
                    e.stopPropagation();
                    setEditingMarker(m.id);
                  }}
                />
              );
            })}
            {editing && (
              <MarkerEditor
                key={editing.id}
                left={frameToX(editing.frame, ppf)}
                label={editing.label ?? ""}
                kind={editing.kind}
                onDone={(label, kind) => {
                  setEditingMarker(null);
                  const op = editMarkerOp(editing, label, kind);
                  if (op) props.onCommit([op]);
                }}
                onCancel={() => setEditingMarker(null)}
              />
            )}
          </div>
        </div>
        {rows.slice(first, last).map((row, k) => {
          const ri = first + k;
          const l = row.l;
          if (row.kind === "prop") {
            const label = pathLabel(l, row.path);
            return (
              <div
                key={`${l.id}|${row.path}`}
                className="tl-row tl-prop"
                style={{ top: RULER_H + ri * ROW_H, height: ROW_H }}
                data-testid={`prop-row-${l.id}-${row.path}`}
                data-layer-id={l.id}
              >
                <div
                  className="tl-name tl-prop-name"
                  style={{ width: NAME_W }}
                  onPointerDown={() =>
                    props.onGraphTarget?.({ layerId: l.id, path: row.path })
                  }
                >
                  <span className="tl-label">{label}</span>
                </div>
                <div
                  className="tl-track"
                  onPointerDown={(e) => {
                    // 何も無い所を押す＝キーの選択を外す
                    if (e.button === 0 && e.target === e.currentTarget)
                      props.onSelectKeys?.([]);
                  }}
                >
                  {keysAt(l, row.path).map((kf) => {
                    const id = keyId({
                      layerId: l.id,
                      path: row.path,
                      frame: kf.frame,
                    });
                    return (
                      <span
                        key={kf.frame}
                        role="button"
                        className={`tl-kf kf-${kf.interpolation}${keySel.has(id) ? " selected" : ""}`}
                        data-testid={`kf-${l.id}-${row.path}-${kf.frame}`}
                        aria-label={`${label}のキー（${kf.frame}）`}
                        aria-pressed={keySel.has(id)}
                        title={`${label}のキー（${kf.frame}）＝押して選ぶ（Shift で足す）・掴んで動かす・Delete で消す・Ctrl で直線に・F9 でイージーイーズ・Ctrl+Alt+H で止める`}
                        style={{ left: frameToX(kf.frame, ppf) }}
                        onPointerDown={(e) =>
                          startKey(e, l, row.path, kf.frame)
                        }
                      />
                    );
                  })}
                </div>
              </div>
            );
          }
          const i = row.li;
          const isSel = selected.has(l.id);
          const dropTarget =
            drag?.kind === "order" &&
            drag.moved &&
            drag.to === i &&
            drag.id !== l.id;
          const how = props.revealed?.get(l.id);
          return (
            <div
              key={l.id}
              className={`tl-row${isSel ? " selected" : ""}${dropTarget ? " drop" : ""}`}
              style={{ top: RULER_H + ri * ROW_H, height: ROW_H }}
              data-testid={`row-${l.id}`}
              data-layer-id={l.id}
            >
              <div
                className="tl-name"
                style={{ width: NAME_W }}
                onPointerDown={(e) => startName(e, l, i, ri)}
                onDoubleClick={() => setRenaming(l.id)}
              >
                <button
                  type="button"
                  className="tl-toggle tl-twirl"
                  aria-label={`${l.name}の値を開く`}
                  aria-expanded={how != null}
                  title="値の行を開く・閉じる（U＝キーフレームのある値だけ）"
                  onClick={() => props.onToggleReveal?.(l.id)}
                >
                  {how ? "▾" : "▸"}
                </button>
                <button
                  type="button"
                  className="tl-toggle"
                  aria-label="表示"
                  aria-pressed={l.enabled}
                  title="表示（目）"
                  onClick={() => props.onCommit([toggleOp(l, "enabled")])}
                >
                  {l.enabled ? "●" : "○"}
                </button>
                <button
                  type="button"
                  className="tl-toggle"
                  aria-label="ソロ"
                  aria-pressed={l.solo === true}
                  title="ソロ（これだけ見る）"
                  onClick={() => props.onCommit([toggleOp(l, "solo")])}
                >
                  S
                </button>
                <button
                  type="button"
                  className="tl-toggle"
                  aria-label="モーションブラー"
                  aria-pressed={l.motionBlur === true}
                  title="モーションブラー（コンポジションのスイッチも入っているときだけかかる）"
                  onClick={() => props.onCommit([toggleOp(l, "motionBlur")])}
                >
                  M
                </button>
                <button
                  type="button"
                  className="tl-toggle"
                  aria-label="3D"
                  aria-pressed={l.threeD === true}
                  disabled={
                    l.locked || l.type === "camera" || l.type === "audio"
                  }
                  title="3D のレイヤー（奥行き・X/Y の回転・カメラで写る）。外すと奥行きと X/Y の回転は捨てる"
                  onClick={() => props.onCommit([toggle3dOp(l)])}
                >
                  3D
                </button>
                <button
                  type="button"
                  className="tl-toggle"
                  aria-label="錠"
                  aria-pressed={l.locked}
                  title="錠（編集から守る）"
                  onClick={() => props.onCommit([toggleOp(l, "locked")])}
                >
                  {l.locked ? "🔒" : "·"}
                </button>
                {/* 親（AE の「親」の列＝MV-0010 決定5）。付け替えても見た目は保つ */}
                <select
                  className="tl-parent"
                  aria-label={`${l.name}の親`}
                  title="親（付け替えても今の時刻の見た目は保つ）"
                  value={l.parentId ?? ""}
                  disabled={l.locked}
                  onPointerDown={(e) => e.stopPropagation()}
                  onChange={(e) => {
                    const op = setParentOp(l, e.target.value || null, playhead);
                    if (op) props.onCommit([op]);
                  }}
                >
                  <option value="">親なし</option>
                  {parentCandidates(comp, l.id).map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                    </option>
                  ))}
                </select>
                {renaming === l.id ? (
                  <input
                    className="tl-rename"
                    aria-label="レイヤーの名前"
                    defaultValue={l.name}
                    autoFocus
                    onKeyDown={(e) => {
                      e.stopPropagation();
                      if (e.key === "Enter") {
                        const op = renameOp(l, e.currentTarget.value);
                        setRenaming(null);
                        if (op) props.onCommit([op]);
                      } else if (e.key === "Escape") {
                        setRenaming(null);
                      }
                    }}
                    onBlur={() => setRenaming(null)}
                  />
                ) : (
                  <span className="tl-label" title={l.name}>
                    {l.name}
                  </span>
                )}
              </div>
              <div className="tl-track">
                <div
                  className={`tl-bar type-${l.type}${l.enabled ? "" : " off"}${l.locked ? " locked" : ""}`}
                  data-testid={`bar-${l.id}`}
                  style={{
                    left: frameToX(l.inFrame, ppf),
                    width: Math.max(2, frameToX(l.outFrame - l.inFrame, ppf)),
                  }}
                  onPointerDown={(e) => startBar(e, l)}
                  onDoubleClick={() => {
                    if (l.type === "precomp" && l.compositionId)
                      props.onOpenNested?.(l.compositionId);
                  }}
                  title={
                    l.type === "precomp"
                      ? `${l.name}（${l.inFrame}〜${l.outFrame - 1}）＝ダブルクリックで中を開く`
                      : `${l.name}（${l.inFrame}〜${l.outFrame - 1}）`
                  }
                />
                {/* キーのある時刻（掴んで動かすのは γ0.2＝MV-0008 決定5） */}
                {keyFramesOf(l).map((f) => (
                  <span
                    key={f}
                    className="tl-key"
                    data-testid={`key-${l.id}-${f}`}
                    style={{ left: frameToX(f, ppf) }}
                    aria-hidden="true"
                  />
                ))}
              </div>
            </div>
          );
        })}
        {props.graph && (
          <div
            className="tl-graph"
            style={{
              left: NAME_W,
              top: view.top + RULER_H,
              width: width - NAME_W,
              height: Math.max(80, view.height - RULER_H),
            }}
          >
            {(() => {
              const t = props.graph.target;
              const l = t && shown.find((x) => x.id === t.layerId);
              const base = t && layers.find((x) => x.id === t.layerId);
              return l && base && t && keysAt(base, t.path).length > 0 ? (
                <GraphView
                  layer={l}
                  base={base}
                  path={t.path}
                  fps={comp.fps.num / comp.fps.den}
                  ppf={ppf}
                  durationFrames={comp.durationFrames}
                  height={Math.max(80, view.height - RULER_H)}
                  mode={props.graph.mode}
                  onMode={props.graph.onMode}
                  onTrial={props.onTrial}
                  onCommit={(ops) => {
                    setSettling({ base: layers, ops });
                    void Promise.resolve(props.onCommit(ops)).then((ok) => {
                      if (ok === false) setSettling(null);
                    });
                  }}
                />
              ) : (
                <p className="muted graph-empty">
                  キーフレームのある値の行（名前か◆）を押すと、ここにグラフが出ます。
                </p>
              );
            })()}
          </div>
        )}
        <div
          className="tl-playhead"
          data-testid="playhead"
          style={{ left: NAME_W + head }}
        />
        {props.assetDragging && dropAt != null && (
          <div
            className="tl-drop"
            data-testid="drop-line"
            style={{ left: NAME_W + frameToX(dropAt, ppf) }}
          />
        )}
      </div>
    </div>
  );
}

/** 目盛り（画素の間隔が詰まりすぎない秒の刻み）。 */
export function rulerTicks(
  comp: Composition,
  ppf: number,
): { frame: number; label: string }[] {
  const fps = comp.fps.num / comp.fps.den;
  const steps = [1 / fps, 0.5, 1, 2, 5, 10, 30, 60, 300];
  const step = steps.find((s) => s * fps * ppf >= 70) ?? 600;
  const out: { frame: number; label: string }[] = [];
  for (let t = 0; t * fps < comp.durationFrames; t += step) {
    const frame = Math.round(t * fps);
    const s = Math.floor(t);
    const f = frame - Math.round(s * fps);
    out.push({
      frame,
      label: `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}${f ? `+${f}` : ""}`,
    });
  }
  return out;
}

/** マーカーの名前と種類を直す小さな欄（ダブルクリックで出る・Enter で決める・Esc でやめる）。 */
function MarkerEditor(props: {
  left: number;
  label: string;
  kind: MarkerKind;
  onDone: (label: string, kind: MarkerKind) => void;
  onCancel: () => void;
}): React.JSX.Element {
  const [label, setLabel] = useState(props.label);
  const [kind, setKind] = useState<MarkerKind>(props.kind);
  return (
    <div
      className="tl-marker-edit"
      style={{ left: props.left }}
      data-testid="marker-editor"
      onPointerDown={(e) => e.stopPropagation()}
    >
      <input
        aria-label="マーカーの名前"
        value={label}
        autoFocus
        onChange={(e) => setLabel(e.target.value)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter") props.onDone(label, kind);
          else if (e.key === "Escape") props.onCancel();
        }}
      />
      <select
        aria-label="マーカーの種類"
        value={kind}
        onChange={(e) => setKind(e.target.value as MarkerKind)}
      >
        {(Object.keys(MARKER_KIND_LABEL) as MarkerKind[]).map((k) => (
          <option key={k} value={k}>
            {MARKER_KIND_LABEL[k]}
          </option>
        ))}
      </select>
      <button type="button" onClick={() => props.onDone(label, kind)}>
        決める
      </button>
    </div>
  );
}
