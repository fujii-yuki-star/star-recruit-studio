//! FFmpeg の引数を組み立てる（純粋＝検査しやすい）。⚠️ 文字列の一致だけで安心しない＝本物の FFmpeg にも通す（tests）。

use mv_core::model::Rational;

/// H.264 を出せる道具（上から順に試す＝[`crate::pick_encoder`]）。
/// ⚠️ α の同梱 FFmpeg（LGPL）には libx264 が無い。あれば使う（本人だけが使う道具＝配布の制約を持ち込まない・ADR-0074）。
pub const H264_ENCODERS: &[&str] = &[
    "libx264",
    "h264_nvenc",
    "h264_amf",
    "h264_qsv",
    "h264_mf",
    "libopenh264",
];

/// 書き出しに混ぜる音1つ。
#[derive(Debug, Clone, PartialEq)]
pub struct AudioInput {
    pub path: String,
    /// 素材の何秒目から使うか。
    pub source_start_sec: f64,
    /// 何秒ぶん使うか。
    pub duration_sec: f64,
    /// 書き出しの何秒目に置くか。
    pub at_sec: f64,
    pub volume_db: f64,
    /// 素材の音の数（1＝モノラル）。⚠️ モノラルは左右に**そのままの大きさ**で配る（FFmpeg の既定は −3 dB 下げる・AE は下げない）。
    pub channels: u32,
}

/// 書き出しで全体の音にかける仕上げ（MV-0022 決定4）＝一定の量だけ上げ下げし、要るときだけ尖りを抑える。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Master {
    /// 上げ下げする量（dB）。
    pub gain_db: f64,
    /// 尖りを抑える上限（真のピークの dBTP）。None＝抑えない。
    pub limit_db: Option<f64>,
}

/// 尖りを抑えるときに上げる速さ（真のピーク＝標本の間の山を見るため 4 倍に上げてから抑える）。
pub const LIMITER_RATE: u32 = 192_000;
/// 尖りを抑える上限の余白（dB）。上げた速さから戻すときに少しはみ出す分。
pub const LIMITER_MARGIN_DB: f64 = 0.5;

/// 書き出しの設定（純粋な値）。
#[derive(Debug, Clone, PartialEq)]
pub struct EncodeSpec {
    pub width: u32,
    pub height: u32,
    pub fps: Rational,
    pub encoder: String,
    pub audio: Vec<AudioInput>,
    pub duration_sec: f64,
    /// 全体の音の仕上げ（None＝そのまま）。
    pub master: Option<Master>,
    pub out: String,
}

fn quality_args(encoder: &str) -> Vec<String> {
    let v: &[&str] = match encoder {
        "libx264" => &["-preset", "slow", "-crf", "16"],
        "h264_nvenc" => &[
            "-preset", "p7", "-tune", "hq", "-rc", "vbr", "-cq", "17", "-b:v", "0",
        ],
        "h264_amf" => &[
            "-quality", "quality", "-rc", "cqp", "-qp_i", "17", "-qp_p", "17",
        ],
        "h264_qsv" => &["-preset", "veryslow", "-global_quality", "17"],
        // Media Foundation と OpenH264 は品質の指定が効きにくい＝ビットレートで（上位 PC 前提で高め）
        _ => &["-b:v", "40M"],
    };
    v.iter().map(|s| s.to_string()).collect()
}

/// 生の RGBA を標準入力で受け、H.264（BT.709・限定範囲）の MP4 にする引数。
pub fn encode_args(s: &EncodeSpec) -> Vec<String> {
    let mut a: Vec<String> = vec!["-hide_banner", "-loglevel", "error", "-y"]
        .into_iter()
        .map(String::from)
        .collect();
    // 映像＝標準入力の生の RGBA（sRGB）
    a.extend(["-f", "rawvideo", "-pix_fmt", "rgba", "-s"].map(String::from));
    a.push(format!("{}x{}", s.width, s.height));
    a.push("-framerate".into());
    a.push(format!("{}/{}", s.fps.num, s.fps.den));
    a.extend(["-i", "-"].map(String::from));
    a.extend(audio_input_args(&s.audio));
    // 音を混ぜる（全体の仕上げは書き出しだけ＝プレビューの音は変えない）
    let mut filter = audio_filter(&s.audio, 1, s.duration_sec);
    if let (Some(m), false) = (s.master, s.audio.is_empty()) {
        filter.push(master_filter(m, "aout", "amaster"));
    }
    // 色＝sRGB → BT.709 の限定範囲（ADR-0069 と同じ考え方）。⚠️ 色の情報（VUI）を書かない道具があるので、流れに直接書き込む。
    filter.push("[0:v]scale=out_color_matrix=bt709:out_range=tv:flags=accurate_rnd+full_chroma_int,format=yuv420p[vout]".into());
    a.push("-filter_complex".into());
    a.push(filter.join(";"));
    a.extend(["-map", "[vout]"].map(String::from));
    if !s.audio.is_empty() {
        let label = if s.master.is_some() {
            "[amaster]"
        } else {
            "[aout]"
        };
        a.extend(["-map", label, "-c:a", "aac", "-b:a", "320k"].map(String::from));
    }
    a.extend(["-c:v".to_string(), s.encoder.clone()]);
    a.extend(quality_args(&s.encoder));
    a.extend(
        [
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-colorspace",
            "bt709",
            "-color_range",
            "tv",
        ]
        .map(String::from),
    );
    a.extend(["-bsf:v", "h264_metadata=colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1:video_full_range_flag=0"].map(String::from));
    a.extend(["-movflags", "+faststart", "-f", "mp4"].map(String::from));
    a.push(s.out.clone());
    a
}

/// 音の素材を入力に足す引数（素材の使う範囲だけ読む）。
fn audio_input_args(audio: &[AudioInput]) -> Vec<String> {
    let mut a = Vec::new();
    for au in audio {
        a.extend([
            "-ss".to_string(),
            fmt(au.source_start_sec),
            "-t".into(),
            fmt(au.duration_sec),
            "-i".into(),
            au.path.clone(),
        ]);
    }
    a
}

/// 音を混ぜる filter（`[aout]` に 48kHz ステレオで出す）。`first_input`＝音の最初の入力の番号。
/// ⚠️ **書き出しとプレビューの両方がこれを通す**＝混ぜ方を1か所に（MV-0007 未解決→プレビューの音）。
fn audio_filter(audio: &[AudioInput], first_input: usize, duration_sec: f64) -> Vec<String> {
    let mut filter = Vec::new();
    if audio.is_empty() {
        return filter;
    }
    let mut labels = String::new();
    for (i, au) in audio.iter().enumerate() {
        let delay_ms = (au.at_sec * 1000.0).round().max(0.0) as i64;
        let to_stereo = if au.channels == 1 {
            "pan=stereo|c0=c0|c1=c0,aresample=48000"
        } else {
            "aformat=sample_rates=48000:channel_layouts=stereo"
        };
        filter.push(format!(
            "[{}:a]{to_stereo},adelay={delay_ms}:all=1,volume={}dB[a{i}]",
            i + first_input,
            fmt(au.volume_db)
        ));
        labels.push_str(&format!("[a{i}]"));
    }
    // ⚠️ normalize=0＝重ねても勝手に小さくしない（音量はレイヤーの設定どおり）
    filter.push(format!(
        "{labels}amix=inputs={}:duration=longest:normalize=0,apad,atrim=0:{}[aout]",
        audio.len(),
        fmt(duration_sec)
    ));
    filter
}

/// プレビューの音＝書き出しと同じ混ぜ方の音を、生の 32 ビット浮動小数（ステレオ・`sample_rate`）で標準出力へ出す引数。
pub fn mix_args(audio: &[AudioInput], duration_sec: f64, sample_rate: u32) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostdin"]
        .map(String::from)
        .to_vec();
    a.extend(audio_input_args(audio));
    let mut filter = audio_filter(audio, 0, duration_sec);
    // 機器の速さが 48kHz でなければ、混ぜたあとに合わせる（混ぜ方は書き出しと同じまま）
    filter.push(format!("[aout]aresample={sample_rate}[pout]"));
    a.push("-filter_complex".into());
    a.push(filter.join(";"));
    a.extend(["-map", "[pout]", "-f", "f32le", "-ac", "2", "-"].map(String::from));
    a
}

/// 全体の仕上げの filter（`[from]` → `[to]`）。尖りを抑えるときは 4 倍に上げて先読みのリミッタ（自動の音量合わせは切る・遅れは戻す）。
pub fn master_filter(m: Master, from: &str, to: &str) -> String {
    let mut f = format!("[{from}]volume={}dB", fmt(m.gain_db));
    if let Some(limit) = m.limit_db {
        let lin = 10f64
            .powf((limit - LIMITER_MARGIN_DB) / 20.0)
            .clamp(0.0625, 1.0);
        f.push_str(&format!(
            ",aresample={LIMITER_RATE},alimiter=limit={}:level=false:latency=true,aresample=48000",
            fmt(lin)
        ));
    }
    f.push_str(&format!("[{to}]"));
    f
}

/// 混ぜた音全体の大きさを測る引数（BS.1770＝FFmpeg の `ebur128`・真のピークも）。結果は標準エラーの要約＝[`parse_ebur128`]。
/// `master` を渡すと仕上げたあとの音を測る（書き出しの検査で使う）。
pub fn measure_args(
    audio: &[AudioInput],
    duration_sec: f64,
    master: Option<Master>,
) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-nostdin", "-loglevel", "info"]
        .map(String::from)
        .to_vec();
    a.extend(audio_input_args(audio));
    let mut filter = audio_filter(audio, 0, duration_sec);
    let from = match master {
        Some(m) => {
            filter.push(master_filter(m, "aout", "amaster"));
            "amaster"
        }
        None => "aout",
    };
    filter.push(format!("[{from}]ebur128=peak=true:framelog=quiet[m]"));
    a.push("-filter_complex".into());
    a.push(filter.join(";"));
    a.extend(["-map", "[m]", "-f", "null", "-"].map(String::from));
    a
}

/// `ebur128` の要約から（統合ラウドネス LUFS, 真のピーク dBTP）を読む。無音のピークは -inf。
pub fn parse_ebur128(text: &str) -> Option<(f64, f64)> {
    let summary = &text[text.rfind("Summary:")?..];
    let value = |section: &str, key: &str| -> Option<f64> {
        let rest = &summary[summary.find(section)?..];
        let line = rest.lines().find(|l| l.trim_start().starts_with(key))?;
        line.trim_start()[key.len()..]
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    };
    Some((
        value("Integrated loudness:", "I:")?,
        value("True peak:", "Peak:")?,
    ))
}

/// その道具が本当に使えるか確かめる引数（書き出す大きさの2コマを捨て先へ）。
pub fn probe_encoder_args(encoder: &str, width: u32, height: u32) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"]
        .map(String::from)
        .to_vec();
    a.push(format!("color=c=black:s={width}x{height}:d=0.1:r=30"));
    a.extend(["-frames:v", "2", "-c:v"].map(String::from));
    a.push(encoder.into());
    a.extend(["-pix_fmt", "yuv420p", "-f", "null", "-"].map(String::from));
    a
}

/// 小数を FFmpeg に渡す形（指数表記にしない）。
pub fn fmt(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(audio: Vec<AudioInput>) -> EncodeSpec {
        EncodeSpec {
            width: 1920,
            height: 1080,
            fps: Rational {
                num: 30000,
                den: 1001,
            },
            encoder: "h264_mf".into(),
            audio,
            duration_sec: 3.0,
            master: None,
            out: "o.mp4".into(),
        }
    }

    #[test]
    fn 映像だけ() {
        let a = encode_args(&spec(vec![])).join(" ");
        assert!(
            a.contains("-f rawvideo -pix_fmt rgba -s 1920x1080 -framerate 30000/1001 -i -"),
            "{a}"
        );
        assert!(a.contains("out_color_matrix=bt709:out_range=tv"), "{a}");
        assert!(
            a.contains("matrix_coefficients=1"),
            "色の情報を流れに書く: {a}"
        );
        assert!(!a.contains("[aout]"), "音が無ければ音の流れを作らない: {a}");
        assert!(a.ends_with("-f mp4 o.mp4"), "{a}");
    }

    #[test]
    fn 音は置く時刻と音量どおりに混ぜる() {
        let au = |p: &str, at: f64, db: f64, ch: u32| AudioInput {
            path: p.into(),
            source_start_sec: 0.5,
            duration_sec: 1.0,
            at_sec: at,
            volume_db: db,
            channels: ch,
        };
        let a = encode_args(&spec(vec![
            au("x.wav", 1.25, -6.0, 2),
            au("y.wav", 0.0, 0.0, 1),
        ]));
        let j = a.join(" ");
        assert!(j.contains("-ss 0.5 -t 1 -i x.wav"), "{j}");
        let f = &a[a.iter().position(|x| x == "-filter_complex").unwrap() + 1];
        assert!(f.contains("[1:a]aformat=sample_rates=48000:channel_layouts=stereo,adelay=1250:all=1,volume=-6dB[a0]"), "{f}");
        assert!(
            f.contains("[2:a]pan=stereo|c0=c0|c1=c0,aresample=48000,adelay=0:all=1,volume=0dB[a1]"),
            "モノラルは左右へそのまま: {f}"
        );
        assert!(
            f.contains("[a0][a1]amix=inputs=2:duration=longest:normalize=0,apad,atrim=0:3[aout]"),
            "{f}"
        );
    }

    #[test]
    fn プレビューの音は書き出しと同じ混ぜ方() {
        let au = AudioInput {
            path: "x.wav".into(),
            source_start_sec: 0.5,
            duration_sec: 1.0,
            at_sec: 1.25,
            volume_db: -6.0,
            channels: 1,
        };
        let enc = encode_args(&spec(vec![au.clone()]));
        let ef = &enc[enc.iter().position(|x| x == "-filter_complex").unwrap() + 1];
        let mix = mix_args(&[au], 3.0, 44100);
        let mf = &mix[mix.iter().position(|x| x == "-filter_complex").unwrap() + 1];
        // 入力の番号（書き出しは映像が 0 番）だけが違い、ほかは同じ
        let ea = ef.split(";[0:v]").next().unwrap();
        assert_eq!(
            ea.replace("[1:a]", "[0:a]"),
            mf.split(";[aout]aresample").next().unwrap()
        );
        assert!(mf.ends_with("[aout]aresample=44100[pout]"), "{mf}");
        let j = mix.join(" ");
        assert!(j.contains("-ss 0.5 -t 1 -i x.wav"), "{j}");
        assert!(j.ends_with("-map [pout] -f f32le -ac 2 -"), "{j}");
    }

    #[test]
    fn 小数の書き方() {
        assert_eq!(fmt(1.0), "1");
        assert_eq!(fmt(0.5), "0.5");
        assert_eq!(fmt(-6.0), "-6");
        assert_eq!(fmt(1e-9), "0");
        assert_eq!(fmt(2.0 / 3.0), "0.666667");
    }

    #[test]
    fn 全体の仕上げ_上げ下げだけ_尖りを抑える() {
        let f = master_filter(
            Master {
                gain_db: 3.5,
                limit_db: None,
            },
            "aout",
            "amaster",
        );
        assert_eq!(f, "[aout]volume=3.5dB[amaster]");
        let f = master_filter(
            Master {
                gain_db: -2.0,
                limit_db: Some(-1.0),
            },
            "aout",
            "amaster",
        );
        // -1 dBTP から余白 0.5 dB＝10^(-1.5/20)
        assert_eq!(
            f,
            "[aout]volume=-2dB,aresample=192000,alimiter=limit=0.841395:level=false:latency=true,aresample=48000[amaster]"
        );
    }

    #[test]
    fn 書き出しは仕上げた音を出す_プレビューは仕上げない() {
        let au = AudioInput {
            path: "x.wav".into(),
            source_start_sec: 0.0,
            duration_sec: 1.0,
            at_sec: 0.0,
            volume_db: 0.0,
            channels: 2,
        };
        let mut sp = spec(vec![au.clone()]);
        sp.master = Some(Master {
            gain_db: 1.0,
            limit_db: None,
        });
        let a = encode_args(&sp);
        let f = &a[a.iter().position(|x| x == "-filter_complex").unwrap() + 1];
        assert!(f.contains("[aout]volume=1dB[amaster]"), "{f}");
        assert!(a.join(" ").contains("-map [amaster] -c:a aac"), "{a:?}");
        // 音が無ければ仕上げも無い
        let mut sp = spec(vec![]);
        sp.master = Some(Master {
            gain_db: 1.0,
            limit_db: None,
        });
        assert!(!encode_args(&sp).join(" ").contains("amaster"));
        // プレビューの音は仕上げない
        assert!(!mix_args(&[au], 1.0, 48000).join(" ").contains("volume=1dB"));
    }

    #[test]
    fn 測る引数_仕上げたあとも測れる() {
        let au = AudioInput {
            path: "x.wav".into(),
            source_start_sec: 0.0,
            duration_sec: 1.0,
            at_sec: 0.0,
            volume_db: 0.0,
            channels: 2,
        };
        let a = measure_args(std::slice::from_ref(&au), 2.0, None);
        let f = &a[a.iter().position(|x| x == "-filter_complex").unwrap() + 1];
        assert!(
            f.ends_with("[aout]ebur128=peak=true:framelog=quiet[m]"),
            "{f}"
        );
        assert!(
            a.join(" ").contains("-loglevel info"),
            "要約は info で出る: {a:?}"
        );
        assert!(a.join(" ").ends_with("-map [m] -f null -"), "{a:?}");
        let m = Master {
            gain_db: 2.0,
            limit_db: None,
        };
        let a = measure_args(&[au], 2.0, Some(m));
        let f = &a[a.iter().position(|x| x == "-filter_complex").unwrap() + 1];
        assert!(
            f.ends_with("[aout]volume=2dB[amaster];[amaster]ebur128=peak=true:framelog=quiet[m]"),
            "{f}"
        );
    }

    #[test]
    fn 測った要約を読む() {
        let text = "[Parsed_ebur128_0 @ 0] t: 1.0 M: -20 S: -20 I: -99 LUFS\n\
[Parsed_ebur128_0 @ 0] Summary:\n\n  Integrated loudness:\n    I:         -16.3 LUFS\n    Threshold: -26.5 LUFS\n\n  Loudness range:\n    LRA:         0.0 LU\n\n  True peak:\n    Peak:       -3.2 dBFS\n";
        assert_eq!(parse_ebur128(text), Some((-16.3, -3.2)));
        let silent = "Summary:\n  Integrated loudness:\n    I:         -70.0 LUFS\n  True peak:\n    Peak:       -inf dBFS\n";
        let (i, p) = parse_ebur128(silent).unwrap();
        assert_eq!(i, -70.0);
        assert!(p.is_infinite() && p < 0.0);
        assert_eq!(parse_ebur128("no summary"), None);
        assert_eq!(
            parse_ebur128("Summary:\n  Integrated loudness:\n    I: -10 LUFS\n"),
            None
        );
    }
}
