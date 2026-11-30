import { useEffect, useRef, useState } from "react";
import { previewApi } from "../preview/api";
import { editApi } from "./api";
import { dragDelta, movePositionOp, pickLayerAt, toPanel, toParentDelta, type Bounds, type Point } from "./overlay";
import type { AnimValue, Layer, Op } from "./types";
import { movePathKeyOp, moveTangentOp, pullTangentsOp } from "./motionPath";

/** 道筋の掴んだもの（キー・出の取っ手・入りの取っ手・Alt＋キー＝取っ手を引き出す）。 */
type PathGrab = { layer: Layer; frame: number; kind: "key" | "out" | "in" | "pull"; ops: Op[] };

/**
 * プレビューの上に重ねる透明な面（MV-0008 決定6）。押すとその場所のいちばん手前のレイヤーを選び、選んだものの枠を描く。
 * 掴んで動かすと位置が動く（`Shift` で縦か横だけ）。キーフレームになっていれば今の時刻のキーを打つ。
 * ⚠️ 枠は Rust が描画の核で求める（ここで大きさや変形を書き写さない）。再生中は枠を出さない。
 */
export function PreviewOverlay(props: {
  panel: React.RefObject<HTMLDivElement | null>;
  layers: readonly Layer[];
  selectedId: string | null;
  frame: number;
  playing: boolean;
  /** 中身が変わった印（取り直すため）。 */
  docKey: unknown;
  onSelect: (id: string | null) => void;
  onTrial: (ops: Op[] | null) => void;
  onCommit: (ops: Op[]) => unknown;
  /** 動きのプリセットを運んでいる（離した所のレイヤーに当てる＝MV-0017 決定6）。 */
  presetDragging?: boolean;
  onDropPreset?: (layerId: string) => void;
}): React.JSX.Element | null {
  const { panel, layers, selectedId, frame, playing, docKey } = props;
  const [bounds, setBounds] = useState<Bounds | null>(null);
  const [size, setSize] = useState(0);
  const [drag, setDrag] = useState<{
    x0: number;
    y0: number;
    dx: number;
    dy: number;
    shift: boolean;
    /** 道筋のものを掴んでいれば、どれか（無ければレイヤー全体＝枠を動かして見せる）。 */
    target?: { kind: PathGrab["kind"]; frame: number };
  } | null>(null);
  const start = useRef<{ layer: Layer; value: AnimValue | null; ops: Op[] } | null>(null);
  const pathGrab = useRef<PathGrab | null>(null);

  // 欄の大きさが変わったら取り直す
  useEffect(() => {
    const el = panel.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => setSize((n) => n + 1));
    ro.observe(el);
    return () => ro.disconnect();
  }, [panel]);

  useEffect(() => {
    if (playing) return;
    let alive = true;
    previewApi.bounds().then(
      (b) => {
        if (alive) setBounds(b);
      },
      () => {
        if (alive) setBounds(null);
      },
    );
    return () => {
      alive = false;
    };
  }, [frame, playing, docKey, size]);

  const rect = (): DOMRect | null => panel.current?.getBoundingClientRect() ?? null;
  const dpr = typeof window === "undefined" ? 1 : window.devicePixelRatio || 1;
  const locked = new Set(layers.filter((l) => l.locked).map((l) => l.id));

  const onDown = (e: React.PointerEvent): void => {
    const r = rect();
    if (!r || !bounds || e.button !== 0 || playing) return;
    const id = pickLayerAt(bounds, [e.clientX - r.left, e.clientY - r.top], r.left, r.top, dpr, locked);
    props.onSelect(id);
    const layer = layers.find((l) => l.id === id);
    if (!layer) return;
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
    start.current = { layer, value: null, ops: [] };
    // 掴んだときの位置（今の時刻の値）を Rust に求めてもらう
    void editApi.eval(layer, frame).then((v) => {
      if (start.current?.layer === layer) start.current.value = v["/transform/position"] ?? null;
    });
    setDrag({ x0: e.clientX, y0: e.clientY, dx: 0, dy: 0, shift: e.shiftKey });
  };

  // ── 道筋のキー・取っ手を掴む（MV-0016 決定2） ──
  const startPath = (e: React.PointerEvent, kind: "key" | "out" | "in", frame: number): void => {
    e.stopPropagation();
    if (e.button !== 0 || playing) return;
    const layer = layers.find((l) => l.id === selectedId);
    if (!layer || layer.locked) return;
    (e.currentTarget as Element).setPointerCapture?.(e.pointerId);
    const k = kind === "key" && e.altKey ? "pull" : kind;
    pathGrab.current = { layer, frame, kind: k, ops: [] };
    setDrag({ x0: e.clientX, y0: e.clientY, dx: 0, dy: 0, shift: e.shiftKey, target: { kind: k, frame } });
  };

  const onMove = (e: React.PointerEvent): void => {
    const g = pathGrab.current;
    if (g && drag && bounds) {
      const [dx, dy] = dragDelta(e.clientX - drag.x0, e.clientY - drag.y0, dpr, bounds.scale, e.shiftKey);
      const k = bounds.scale / dpr;
      setDrag({ ...drag, dx: dx * k, dy: dy * k, shift: e.shiftKey });
      // 位置と取っ手は親の座標で書く＝親の向きと大きさの逆を通す（MV-0010 決定5）
      const parentLinear = bounds.layers.find((l) => l.layerId === g.layer.id)?.parentLinear;
      const d = toParentDelta([dx, dy], parentLinear);
      const op =
        dx === 0 && dy === 0
          ? null
          : g.kind === "key"
            ? movePathKeyOp(g.layer, g.frame, d)
            : g.kind === "pull"
              ? pullTangentsOp(g.layer, g.frame, d)
              : moveTangentOp(g.layer, g.frame, g.kind, d);
      g.ops = op ? [op] : [];
      props.onTrial(g.ops.length > 0 ? g.ops : null);
      return;
    }
    const s = start.current;
    if (!drag || !s || !bounds) return;
    const [dx, dy] = dragDelta(e.clientX - drag.x0, e.clientY - drag.y0, dpr, bounds.scale, e.shiftKey);
    // 画面で描く枠の移動（CSS 画素）
    const k = bounds.scale / dpr;
    setDrag({ ...drag, dx: dx * k, dy: dy * k, shift: e.shiftKey });
    if (s.value == null) return;
    // 位置は親の座標で書く＝親の向きと大きさの逆を通す（MV-0010 決定5）
    const parentLinear = bounds.layers.find((l) => l.layerId === s.layer.id)?.parentLinear;
    const local = toParentDelta([dx, dy], parentLinear);
    s.ops = dx === 0 && dy === 0 ? [] : [movePositionOp(s.layer, frame, s.value, local)];
    props.onTrial(s.ops.length > 0 ? s.ops : null);
  };

  // 運んできた動きのプリセットを、離した所のいちばん手前のレイヤーに当てる（錠のかかったものは選ばない）
  const dropPreset = (e: React.PointerEvent): boolean => {
    const r = rect();
    if (!props.presetDragging || !r || !bounds) return false;
    const id = pickLayerAt(bounds, [e.clientX - r.left, e.clientY - r.top], r.left, r.top, dpr, locked);
    if (id) props.onDropPreset?.(id);
    return true;
  };

  const onUp = (): void => {
    const s = start.current;
    const g = pathGrab.current;
    start.current = null;
    pathGrab.current = null;
    setDrag(null);
    if (s && s.ops.length > 0) props.onCommit(s.ops);
    if (g) {
      if (g.ops.length > 0) props.onCommit(g.ops);
      else props.onTrial(null);
    }
  };

  const r = rect();
  const sel = selectedId && bounds && r ? bounds.layers.find((l) => l.layerId === selectedId) : undefined;
  // 枠は、レイヤー全体を掴んでいるときだけ動かして見せる
  const boxDx = drag && !drag.target ? drag.dx : 0;
  const boxDy = drag && !drag.target ? drag.dy : 0;
  const pts =
    sel && r
      ? sel.corners.map((c) => {
          const [x, y] = toPanel(c, r.left, r.top, dpr);
          return [x + boxDx, y + boxDy] as Point;
        })
      : null;
  // 道筋（選んだレイヤーの位置のキーが2つ以上のとき）。掴んでいるものは動かした先で見せる
  const path = sel?.path && r && !playing ? sel.path : null;
  const P = (p: Point): Point => (r ? toPanel(p, r.left, r.top, dpr) : p);
  const moved = (p: Point, kind: PathGrab["kind"], frame: number): Point => {
    const q = P(p);
    const t = drag?.target;
    return drag && t && t.frame === frame && t.kind === kind ? [q[0] + drag.dx, q[1] + drag.dy] : q;
  };

  return (
    <div
      className="preview-overlay"
      data-testid="preview-overlay"
      onPointerDown={onDown}
      onPointerMove={onMove}
      onPointerUp={(e) => {
        if (!dropPreset(e)) onUp();
      }}
      onPointerCancel={onUp}
    >
      {path && (
        <svg className="motion-path" data-testid="motion-path">
          {path.points.map((p, i) => {
            const [x, y] = P(p);
            return <circle key={i} cx={x} cy={y} r={1.5} className="mp-dot" />;
          })}
          {path.keys.map((k) => {
            const at = moved(k.at, "key", k.frame);
            const pulling = drag?.target?.kind === "pull" && drag.target.frame === k.frame;
            const out = pulling && drag ? ([at[0] + drag.dx, at[1] + drag.dy] as Point) : k.out && moved(k.out, "out", k.frame);
            const inn = pulling && drag ? ([at[0] - drag.dx, at[1] - drag.dy] as Point) : k.in && moved(k.in, "in", k.frame);
            return (
              <g key={k.frame}>
                {out && <line x1={at[0]} y1={at[1]} x2={out[0]} y2={out[1]} className="mp-arm" />}
                {inn && <line x1={at[0]} y1={at[1]} x2={inn[0]} y2={inn[1]} className="mp-arm" />}
                <rect
                  x={at[0] - 4}
                  y={at[1] - 4}
                  width={8}
                  height={8}
                  className="mp-key"
                  data-testid={`path-key-${k.frame}`}
                  aria-label={`位置のキー（${k.frame}）＝掴んで動かす・Alt で取っ手を引き出す`}
                  onPointerDown={(e) => startPath(e, "key", k.frame)}
                />
                {out && (
                  <circle
                    cx={out[0]}
                    cy={out[1]}
                    r={4}
                    className="mp-handle"
                    data-testid={`path-out-${k.frame}`}
                    aria-label="出の取っ手"
                    onPointerDown={(e) => startPath(e, "out", k.frame)}
                  />
                )}
                {inn && (
                  <circle
                    cx={inn[0]}
                    cy={inn[1]}
                    r={4}
                    className="mp-handle"
                    data-testid={`path-in-${k.frame}`}
                    aria-label="入りの取っ手"
                    onPointerDown={(e) => startPath(e, "in", k.frame)}
                  />
                )}
              </g>
            );
          })}
        </svg>
      )}
      {pts && !playing && (
        <svg className="sel-box" data-testid="selection-box" aria-hidden="true">
          <polygon points={pts.map((p) => p.join(",")).join(" ")} />
          {pts.map((p, i) => (
            <rect key={i} x={p[0] - 3} y={p[1] - 3} width={6} height={6} />
          ))}
        </svg>
      )}
    </div>
  );
}
