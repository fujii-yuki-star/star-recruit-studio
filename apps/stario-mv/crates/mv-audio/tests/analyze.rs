//! 音の解析（MV-0020）の検査。答えのわかっている作った音（クリック・正弦波・無音）で確かめる。

use mv_audio::*;
use std::f64::consts::PI;

const SR: f64 = SAMPLE_RATE as f64;

/// クリック（短い減衰する雑音）を `times` 秒に置いた音。`loud`＝その拍の大きさ。
fn clicks(duration: f64, times: &[(f64, f32)]) -> Vec<f32> {
    let mut pcm = vec![0.0f32; (duration * SR) as usize];
    // 決まった並びの雑音（毎回同じ）
    let mut seed: u32 = 12345;
    let mut noise = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        ((seed >> 16) as f32 / 32768.0) - 1.0
    };
    for &(t, loud) in times {
        let s = (t * SR) as usize;
        for i in 0..800 {
            if let Some(p) = pcm.get_mut(s + i) {
                *p += loud * noise() * (-(i as f32) / 150.0).exp();
            }
        }
    }
    pcm
}

fn grid(bpm: f64, first: f64, duration: f64) -> Vec<f64> {
    let mut v = vec![];
    let mut t = first;
    while t < duration - 0.1 {
        v.push(t);
        t += 60.0 / bpm;
    }
    v
}

fn sine(hz: f64, amp: f64, duration: f64) -> Vec<f32> {
    (0..(duration * SR) as usize)
        .map(|i| (amp * (2.0 * PI * hz * i as f64 / SR).sin()) as f32)
        .collect()
}

#[test]
fn テンポと拍はクリックの並びと合う() {
    for bpm in [90.0, 120.0, 150.0] {
        let truth = grid(bpm, 0.3, 12.0);
        let f = features(&clicks(
            12.0,
            &truth.iter().map(|t| (*t, 0.8)).collect::<Vec<_>>(),
        ));
        let b = beats(&f, &BeatOptions::default());
        let got = b.bpm.unwrap();
        assert!((got - bpm).abs() < 1.0, "{bpm}: {got}");
        // 拍は本当の拍から 30 ms 以内（最初と最後の 1 拍は外れてもよい）
        let near = truth
            .iter()
            .filter(|t| b.beats.iter().any(|x| (x - *t).abs() < 0.03))
            .count();
        assert!(
            near + 2 >= truth.len(),
            "{bpm}: {near}/{} {:?}",
            truth.len(),
            &b.beats[..4]
        );
    }
}

#[test]
fn 小節の頭は強い拍から数える_拍子を変えられる() {
    // 120 BPM・4 拍目ごとに強い（2 拍目から始まる＝0.8 秒・2.8 秒…が頭）
    let truth = grid(120.0, 0.3, 12.0);
    let marked: Vec<(f64, f32)> = truth
        .iter()
        .enumerate()
        .map(|(i, t)| (*t, if i % 4 == 1 { 1.0 } else { 0.35 }))
        .collect();
    let f = features(&clicks(12.0, &marked));
    let b = beats(&f, &BeatOptions::default());
    let first = b.downbeats[0];
    assert!((first - 0.8).abs() < 0.03, "{:?}", &b.downbeats[..3]);
    assert!(b
        .downbeats
        .windows(2)
        .all(|w| ((w[1] - w[0]) - 2.0).abs() < 0.05));
    // 3 拍子にすれば 3 拍ごと
    let b3 = beats(
        &f,
        &BeatOptions {
            beats_per_bar: 3,
            ..Default::default()
        },
    );
    assert!(b3
        .downbeats
        .windows(2)
        .all(|w| ((w[1] - w[0]) - 1.5).abs() < 0.05));
}

#[test]
fn テンポと最初の拍を渡せば格子で置く_テンポだけなら並びを選ぶ() {
    let f = features(&clicks(
        6.0,
        &grid(120.0, 0.3, 6.0)
            .iter()
            .map(|t| (*t, 0.8))
            .collect::<Vec<_>>(),
    ));
    let b = beats(
        &f,
        &BeatOptions {
            bpm: Some(100.0),
            first_beat_sec: Some(0.5),
            ..Default::default()
        },
    );
    assert_eq!(b.bpm, Some(100.0));
    assert!((b.beats[0] - 0.5).abs() < 1e-9 && (b.beats[1] - 1.1).abs() < 1e-9);
    assert!(*b.beats.last().unwrap() <= f.duration_sec);
    // テンポだけ＝推定を飛ばして、そのテンポで並びを選ぶ
    let b = beats(
        &f,
        &BeatOptions {
            bpm: Some(120.0),
            ..Default::default()
        },
    );
    assert_eq!(b.bpm, Some(120.0));
    assert!(
        b.beats.iter().any(|x| (x - 1.3).abs() < 0.03),
        "{:?}",
        &b.beats[..4]
    );
    // 最初の拍だけ＝テンポは推定して格子
    let b = beats(
        &f,
        &BeatOptions {
            first_beat_sec: Some(0.3),
            ..Default::default()
        },
    );
    assert!((b.bpm.unwrap() - 120.0).abs() < 1.0);
    assert!((b.beats[2] - 1.3).abs() < 0.02, "{:?}", &b.beats[..3]);
}

#[test]
fn 無音は拍もテンポも無い() {
    let f = features(&vec![0.0; (3.0 * SR) as usize]);
    let b = beats(&f, &BeatOptions::default());
    assert_eq!(b.bpm, None);
    assert!(b.beats.is_empty() && b.downbeats.is_empty());
    assert!(f.wave_peak.iter().all(|v| *v == 0));
}

#[test]
fn 波形は最大と実効値_長さ() {
    let f = features(&sine(440.0, 0.5, 2.0));
    assert!((f.duration_sec - 2.0).abs() < 1e-3);
    assert_eq!(f.wave_peak.len(), 200);
    let mid = 100;
    assert!(
        (level(f.wave_peak[mid]) - 0.5).abs() < 0.01,
        "{}",
        f.wave_peak[mid]
    );
    assert!(
        (level(f.wave_rms[mid]) - 0.5 / 2f64.sqrt()).abs() < 0.01,
        "{}",
        f.wave_rms[mid]
    );
    assert!((f.hop_sec - 512.0 / SR).abs() < 1e-12);
    assert_eq!(f.bands3.len(), f.onset.len());
    assert_eq!(f.bands3.len(), (2.0 * SR / 512.0).ceil() as usize);
}

#[test]
fn 音域は低音_中音_高音で分かれる_表示用の帯も() {
    let edges = display_edges();
    for (hz, band) in [(100.0, 0), (1000.0, 1), (6000.0, 2)] {
        let f = features(&sine(hz, 0.5, 1.0));
        let m = f.bands3.len() / 2;
        let row = f.bands3[m];
        let others: Vec<u8> = (0..3).filter(|i| *i != band).map(|i| row[i]).collect();
        assert!(
            others.iter().all(|o| row[band] > o + 60),
            "{hz} Hz: {row:?}"
        );
        // 満幅の半分の正弦＝約 -6 dB＝0〜1 で約 0.9
        assert!(
            (level(row[band]) - 0.9).abs() < 0.06,
            "{hz} Hz: {}",
            level(row[band])
        );
        // 表示用の帯は、その周波数を含む帯（低い所は帯が 1 つの線〔約 10.8 Hz〕より狭いので隣も可）がいちばん大きい
        let r24 = f.bands24[m];
        let k = (0..DISPLAY_BANDS).max_by_key(|i| r24[*i]).unwrap();
        let has = |i: usize| edges[i] <= hz && hz <= edges[i + 1];
        assert!(
            has(k) || (k > 0 && has(k - 1)) || (k + 1 < DISPLAY_BANDS && has(k + 1)),
            "{hz} Hz: 帯 {k} {:?}",
            &edges[k..k + 2]
        );
    }
}

#[test]
fn キャッシュは指紋で置いて読み直す_版が違えば作り直す_指紋が無ければ置かない() {
    let d = tempfile::tempdir().unwrap();
    let wav = d.path().join("c.wav");
    let pcm: Vec<f32> = clicks(
        3.0,
        &grid(120.0, 0.3, 3.0)
            .iter()
            .map(|t| (*t, 0.8))
            .collect::<Vec<_>>(),
    );
    // wav_f32 は 2 チャンネル（左右を交互）＝同じ音を両方へ
    let stereo: Vec<f32> = pcm.iter().flat_map(|x| [*x, *x]).collect();
    std::fs::write(&wav, mv_export::wav_f32(SAMPLE_RATE, &stereo)).unwrap();
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    let ffmpeg = mv_export::locate_ffmpeg(
        None,
        &[repo.join("src-tauri/resources/ffmpeg/bin/ffmpeg.exe")],
    )
    .expect("FFmpeg が見つからない（CI では入れてから回す）");
    let sha = "ab".repeat(32);
    let (f1, cached) = load_or_analyze(&ffmpeg, d.path(), &wav, Some(&sha)).unwrap();
    assert!(!cached);
    let p = cache_path(d.path(), &sha);
    assert!(
        p.ends_with(format!("{sha}-v{ANALYSIS_VERSION}.json")),
        "{p:?}"
    );
    assert!(p.exists());
    let (f2, cached) = load_or_analyze(&ffmpeg, d.path(), &wav, Some(&sha)).unwrap();
    assert!(cached);
    assert_eq!(f1, f2);
    assert!((f1.duration_sec - 3.0).abs() < 0.01);
    // 版の違うキャッシュは使わない
    let mut old = f1.clone();
    old.version = ANALYSIS_VERSION + 1;
    old.duration_sec = 99.0;
    std::fs::write(&p, serde_json::to_string(&old).unwrap()).unwrap();
    let (f3, cached) = load_or_analyze(&ffmpeg, d.path(), &wav, Some(&sha)).unwrap();
    assert!(!cached && (f3.duration_sec - 3.0).abs() < 0.01);
    // 指紋が無い＝置かない
    let other = tempfile::tempdir().unwrap();
    let (_, cached) = load_or_analyze(&ffmpeg, other.path(), &wav, None).unwrap();
    assert!(!cached);
    assert!(!other.path().join("cache").exists());
    // 音の無いファイル＝知らせる
    let bad = d.path().join("x.wav");
    std::fs::write(&bad, b"not audio").unwrap();
    assert!(load_or_analyze(&ffmpeg, d.path(), &bad, None).is_err());
}

#[test]
fn テンポは細かく求める() {
    for bpm in [123.4, 97.3] {
        let truth = grid(bpm, 0.2, 20.0);
        let f = features(&clicks(
            20.0,
            &truth.iter().map(|t| (*t, 0.8)).collect::<Vec<_>>(),
        ));
        let got = beats(&f, &BeatOptions::default()).bpm.unwrap();
        assert!((got - bpm).abs() < 0.1, "{bpm}: {got}");
    }
}

#[test]
fn 拍が抜けても裏の弱い音があっても間隔どおりに並べる() {
    // 120 BPM・3 拍に 1 つ抜く・裏（+0.25 秒）に弱い音
    let truth = grid(120.0, 0.3, 12.0);
    let mut hits: Vec<(f64, f32)> = truth
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 3 != 2)
        .map(|(_, t)| (*t, 0.8))
        .collect();
    hits.extend(truth.iter().map(|t| (t + 0.25, 0.3)));
    let f = features(&clicks(12.0, &hits));
    let b = beats(
        &f,
        &BeatOptions {
            bpm: Some(120.0),
            ..Default::default()
        },
    );
    // 拍は表（抜けた所も）に並び、裏には来ない
    let on = truth
        .iter()
        .filter(|t| b.beats.iter().any(|x| (x - *t).abs() < 0.03))
        .count();
    assert!(
        on + 2 >= truth.len(),
        "{on}/{} {:?}",
        truth.len(),
        &b.beats[..6]
    );
    let off = b
        .beats
        .iter()
        .filter(|x| truth.iter().any(|t| (*x - (t + 0.25)).abs() < 0.03))
        .count();
    assert_eq!(off, 0, "{:?}", &b.beats[..6]);
}

#[test]
fn 続く雑音の上のクリックでもテンポと拍を取る() {
    let truth = grid(120.0, 0.3, 12.0);
    let mut pcm = clicks(12.0, &truth.iter().map(|t| (*t, 0.8)).collect::<Vec<_>>());
    // だんだん大きくなる雑音（決まった並び）
    let mut seed: u32 = 99;
    let n = pcm.len();
    for (i, p) in pcm.iter_mut().enumerate() {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        let r = ((seed >> 16) as f32 / 32768.0) - 1.0;
        *p += r * 0.25 * (i as f32 / n as f32);
    }
    let f = features(&pcm);
    let b = beats(&f, &BeatOptions::default());
    assert!((b.bpm.unwrap() - 120.0).abs() < 1.0, "{:?}", b.bpm);
    let near = truth
        .iter()
        .filter(|t| b.beats.iter().any(|x| (x - *t).abs() < 0.03))
        .count();
    assert!(near + 2 >= truth.len(), "{near}/{}", truth.len());
}

#[test]
fn 区切りの候補は音の様子が変わる小節の頭() {
    // 120 BPM・4 拍子・32 小節（1 小節 2 秒）。0〜7 小節はクリックだけ・8〜15 は低音・16〜23 は中音・24〜31 はクリックだけ
    let first = 0.3;
    let truth = grid(120.0, first, 64.3);
    let hits: Vec<(f64, f32)> = truth
        .iter()
        .enumerate()
        .map(|(i, t)| (*t, if i % 4 == 0 { 0.9 } else { 0.5 }))
        .collect();
    let mut pcm = clicks(64.3, &hits);
    for (i, p) in pcm.iter_mut().enumerate() {
        let t = i as f64 / SR;
        let bar = ((t - first) / 2.0).floor();
        if (8.0..16.0).contains(&bar) {
            *p += (0.4 * (2.0 * PI * 80.0 * t).sin()) as f32;
        } else if (16.0..24.0).contains(&bar) {
            *p += (0.3 * (2.0 * PI * 1000.0 * t).sin()) as f32;
        }
    }
    let f = features(&pcm);
    let b = beats(&f, &BeatOptions::default());
    let s = sections(&f, &b);
    for want in [16.3, 32.3, 48.3] {
        assert!(s.iter().any(|x| (x - want).abs() < 0.05), "{want}: {s:?}");
    }
    assert!(s.len() <= 4, "{s:?}");
    assert!(
        s.windows(2).all(|w| w[1] - w[0] >= 8.0 - 0.1),
        "4 小節（8 秒）以上あける: {s:?}"
    );
    // 小節が足りなければ空
    let short = features(&clicks(
        6.0,
        &grid(120.0, 0.3, 6.0)
            .iter()
            .map(|t| (*t, 0.8))
            .collect::<Vec<_>>(),
    ));
    assert!(sections(&short, &beats(&short, &BeatOptions::default())).is_empty());
}

#[test]
fn 区切りの候補どうしは4小節あける() {
    // 32 小節。8・10・12 小節から音を1つずつ重ねる＝変わり目が 2 小節おきに続く（前後 4 小節の違いの山が近くに並ぶ）
    let first = 0.3;
    let truth = grid(120.0, first, 64.3);
    let hits: Vec<(f64, f32)> = truth
        .iter()
        .enumerate()
        .map(|(i, t)| (*t, if i % 4 == 0 { 0.9 } else { 0.5 }))
        .collect();
    let mut pcm = clicks(64.3, &hits);
    for (i, p) in pcm.iter_mut().enumerate() {
        let t = i as f64 / SR;
        let bar = ((t - first) / 2.0).floor();
        for (from, hz) in [(8.0, 80.0), (10.0, 1000.0), (12.0, 3000.0)] {
            if bar >= from {
                *p += (0.3 * (2.0 * PI * hz * t).sin()) as f32;
            }
        }
    }
    let f = features(&pcm);
    let s = sections(&f, &beats(&f, &BeatOptions::default()));
    assert!(!s.is_empty(), "{s:?}");
    assert!(
        s.windows(2).all(|w| w[1] - w[0] >= 8.0 - 0.1),
        "4 小節（8 秒）以上あける: {s:?}"
    );
}
