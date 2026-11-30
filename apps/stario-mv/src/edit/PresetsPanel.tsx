import { useState } from "react";
import type { PresetInfo } from "./api";
import { filterPresets, presetSummary } from "./presets";

/**
 * 動きのプリセットの欄（MV-0017 決定6・AE の「エフェクト＆プリセット」）。
 * 言葉で絞る・ダブルクリックか「当てる」で選んだレイヤーに今の時刻から当てる・タイムラインやプレビューのレイヤーへ運んで当てる・
 * 「保存…」で選んだ値を名前を付けて保存する・自分で保存したものは消せる（ごみ箱へ）。
 * ⚠️ 運ぶのは Pointer Events（素材の一覧と同じ）。
 */
export function PresetsPanel(props: {
  presets: readonly PresetInfo[];
  canApply: boolean;
  disabled: boolean;
  onApply: (name: string) => void;
  onDragStart: (name: string) => void;
  onSave: (name: string, overwrite: boolean) => void;
  onDelete: (name: string) => void;
  /** 保存・消す・読めないファイルの知らせ。 */
  message?: { text: string; warn: boolean } | null;
  /** 読めないファイルの知らせ（操作の知らせとは別）。 */
  broken?: string | null;
}): React.JSX.Element {
  const [query, setQuery] = useState("");
  const [saving, setSaving] = useState(false);
  const [name, setName] = useState("");
  const list = filterPresets(props.presets, query);
  const exists = props.presets.find((p) => p.name === name.trim());
  const submit = (): void => {
    const n = name.trim();
    if (!n) return;
    props.onSave(n, exists != null && !exists.builtin);
    setSaving(false);
    setName("");
  };
  return (
    <div className="presets-panel">
      <div className="assets-head">
        <h2>動きのプリセット</h2>
        <button
          type="button"
          disabled={props.disabled}
          onClick={() => setSaving((v) => !v)}
          title="選んだキーの値（キーを選んでいなければ、選んだレイヤーの動いている値）を、今の時刻を基準に保存する"
        >
          保存…
        </button>
      </div>
      {saving && (
        <div className="preset-save">
          <input
            aria-label="プリセットの名前"
            placeholder="名前"
            value={name}
            autoFocus
            onChange={(e) => setName(e.target.value)}
            onKeyDown={(e) => {
              e.stopPropagation();
              if (e.key === "Enter") submit();
              else if (e.key === "Escape") setSaving(false);
            }}
          />
          <button
            type="button"
            disabled={!name.trim() || exists?.builtin}
            onClick={submit}
          >
            {exists && !exists.builtin ? "上書き" : "保存"}
          </button>
          {exists?.builtin && (
            <span className="muted">同梱と同じ名前は使えません</span>
          )}
          <span className="muted preset-hint">
            位置と回転は今の時刻の値を基準に保存します。止まった所（すべり込むなら最後のキー）で保存すると、当てたレイヤーはその場所に止まります。
          </span>
        </div>
      )}
      {props.broken && (
        <p className="preset-msg warn" role="alert">
          {props.broken}
        </p>
      )}
      {props.message && (
        <p
          className={`preset-msg${props.message.warn ? " warn" : ""}`}
          role={props.message.warn ? "alert" : "status"}
        >
          {props.message.text}
        </p>
      )}
      <input
        className="preset-search"
        aria-label="プリセットを探す"
        placeholder="探す"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => e.stopPropagation()}
      />
      {list.length === 0 && (
        <p className="muted">
          {props.presets.length === 0
            ? "読み込んでいます…"
            : "見つかりません。"}
        </p>
      )}
      <ul className="presets">
        {list.map((p) => (
          <li
            key={p.name}
            data-testid={`preset-${p.name}`}
            title={`${p.description ?? p.name}＝ダブルクリックで選んだレイヤーに今の時刻から当てる・レイヤーへ運んでも当てられる`}
            onDoubleClick={() => props.onApply(p.name)}
            onPointerDown={(e) => {
              if (
                e.button !== 0 ||
                props.disabled ||
                (e.target as HTMLElement).closest("button")
              )
                return;
              e.preventDefault();
              props.onDragStart(p.name);
            }}
          >
            <span className="asset-name">
              {p.builtin && <span className="kind">同梱</span>} {p.name}
            </span>
            <span className="asset-meta">{presetSummary(p)}</span>
            <span className="preset-actions">
              <button
                type="button"
                disabled={!props.canApply}
                onClick={() => props.onApply(p.name)}
                title="選んだレイヤーに今の時刻から当てる"
              >
                当てる
              </button>
              {!p.builtin && (
                <button
                  type="button"
                  onClick={() => props.onDelete(p.name)}
                  title="このプリセットをごみ箱へ移す"
                >
                  消す
                </button>
              )}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}
