//! 十万篇笔记规模的知识库性能测量工具。
//!
//! 用法：
//! `cargo run --release -p knowledge --example bench -- /tmp/ro-bench-100k --generate`
//!
//! 生成内容确定，可重复测量；输出扫描、索引、搜索耗时（中位数与 P95）与结果校验。

use std::fs;
use std::hint::black_box;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use knowledge::{LibraryIndex, search_vault};
use vault::{EntryKind, scan_vault, VaultRoot};

const NOTE_COUNT: usize = 100_000;
const FOLDER_COUNT: usize = 100;
const RARE_INDEX: usize = 73_421;
const RARE_QUERY: &str = "稀有词-73421";

fn main() {
    let mut args = std::env::args_os().skip(1);
    let root = match args.next() {
        Some(path) => PathBuf::from(path),
        None => {
            eprintln!("用法：bench <vault_dir> [--generate]");
            std::process::exit(2);
        }
    };
    let flags: Vec<std::ffi::OsString> = args.collect();
    let generate = flags.iter().any(|arg| arg == "--generate");
    let single = flags.iter().any(|arg| arg == "--single");
    let marker = root.join(".bench-ready");
    if generate || !marker.exists() {
        println!("生成样本库：{}", root.display());
        let started = Instant::now();
        generate_vault(&root);
        let _ = fs::write(&marker, "ready");
        println!("生成完成：{} ms", started.elapsed().as_millis());
    }
    if single {
        measure_single_index(&root);
        return;
    }
    run_measurements(&root);
}

/// 仅构建一次索引并输出进程 RSS，用于单独测量索引占用的常驻内存。
fn measure_single_index(root: &std::path::Path) {
    let vault = VaultRoot::open(root).expect("打开样本库");
    println!("建索引前进程 RSS：{:.1} MB", current_rss_mb());
    let listing = scan_vault(&vault).expect("扫描样本库");
    let started = Instant::now();
    let library = LibraryIndex::from_vault(&vault, &listing);
    println!(
        "单次索引：{} ms，{} 篇；索引后进程 RSS：{:.1} MB",
        started.elapsed().as_millis(),
        library.notes().count(),
        current_rss_mb()
    );
    black_box(library);
}

fn generate_vault(root: &std::path::Path) {
    fs::create_dir_all(root).expect("创建样本库目录");
    for folder in 0..FOLDER_COUNT {
        fs::create_dir_all(root.join(format!("folder-{folder:03}"))).expect("创建目录");
    }
    fs::create_dir_all(root.join(".obsidian")).expect("创建排除目录");
    fs::write(
        root.join(".obsidian/secret.md"),
        format!("# 排除目录\n\n{RARE_QUERY} 性能优化\n"),
    )
    .expect("写入排除目录样本");
    for index in 0..NOTE_COUNT {
        let path = note_path(root, index);
        fs::write(path, note_content(index)).expect("写入笔记");
    }
    for index in 0..200 {
        fs::write(root.join(format!("附件-{index:03}.png")), [0x89, b'P', b'N', b'G'])
            .expect("写入附件");
    }
}

fn note_path(root: &std::path::Path, index: usize) -> PathBuf {
    root.join(format!("folder-{:03}", index % FOLDER_COUNT))
        .join(format!("note-{index:06}.md"))
}

fn note_content(index: usize) -> String {
    let mut content = format!("# note-{index:06}\n\n");
    content.push_str(&format!("#标签{}\n\n", index % 20));
    if index == RARE_INDEX {
        content.push_str(&format!("这里出现一次 {RARE_QUERY}。\n\n"));
    }
    let paragraph = "性能优化与知识管理是本地笔记应用的核心关注点，Knowledge base notes in English too.\n\n";
    let lines = match index % 10 {
        0 => 60,
        1..=3 => 15,
        _ => 5,
    };
    for line in 0..lines {
        content.push_str(paragraph);
        if line % 3 == 0 {
            let link_a = (index + line * 7 + 1) % NOTE_COUNT;
            let link_b = (index * 3 + line + 2) % NOTE_COUNT;
            content.push_str(&format!(
                "- 关联 [[note-{link_a:06}]] 与 [[note-{link_b:06}]]\n"
            ));
        }
    }
    if index % 50 == 0 {
        content.push_str("\n```rust\nfn main() { println!(\"性能优化\"); }\n```\n");
    }
    content
}

fn run_measurements(root: &std::path::Path) {
    let vault = VaultRoot::open(root).expect("打开样本库");
    println!("开始前进程 RSS：{:.1} MB", current_rss_mb());

    let mut scan_samples = Vec::new();
    let mut index_samples = Vec::new();
    let mut listing = None;
    for _ in 0..5 {
        let started = Instant::now();
        let scanned = scan_vault(&vault).expect("扫描样本库");
        scan_samples.push(started.elapsed());
        let started = Instant::now();
        let library = LibraryIndex::from_vault(&vault, &scanned);
        index_samples.push(started.elapsed());
        black_box(&library);
        drop(library);
        listing = Some(scanned);
    }
    let listing = listing.expect("至少测量一次");
    let notes: Vec<PathBuf> = listing.notes().map(|entry| entry.relative.clone()).collect();
    let attachment_count = listing
        .entries()
        .iter()
        .filter(|entry| entry.kind == EntryKind::Attachment)
        .count();
    println!(
        "扫描：{} 个条目 / {} 篇笔记 / {} 个附件；中位数 {:.1} ms，P95 {:.1} ms",
        listing.entries().len(),
        notes.len(),
        attachment_count,
        median(&scan_samples).as_secs_f64() * 1000.,
        p95(&scan_samples).as_secs_f64() * 1000.,
    );
    println!(
        "索引：中位数 {:.1} ms，P95 {:.1} ms",
        median(&index_samples).as_secs_f64() * 1000.,
        p95(&index_samples).as_secs_f64() * 1000.,
    );

    let library = LibraryIndex::from_vault(&vault, &listing);
    println!("索引后进程 RSS：{:.1} MB", current_rss_mb());
    verify_results(&notes, &library);
    measure_search(&vault, &notes);
    verify_mutations(&vault, root);
    println!("结束后进程 RSS：{:.1} MB", current_rss_mb());
}

fn verify_results(notes: &[PathBuf], library: &LibraryIndex) {
    assert_eq!(notes.len(), NOTE_COUNT, "笔记数量应与样本一致");
    assert_eq!(
        library.notes().count(),
        NOTE_COUNT,
        "索引数量应与样本一致"
    );
    assert!(
        !notes.iter().any(|path| path.starts_with(".obsidian")),
        "索引不应包含排除目录"
    );
}

fn measure_search(vault: &VaultRoot, notes: &[PathBuf]) {
    let categories: [(&str, &str); 4] = [
        ("文件名", "note-042137"),
        ("正文", "性能优化"),
        ("稀有词", RARE_QUERY),
        ("无匹配", "不存在的检索词xyz"),
    ];
    for (label, query) in categories {
        let mut samples = Vec::new();
        let mut count = 0;
        let mut first_valid = Duration::ZERO;
        for _ in 0..5 {
            let started = Instant::now();
            let hits = search_vault(vault, notes, query);
            let elapsed = started.elapsed();
            samples.push(elapsed);
            count = hits.len();
            if !hits.is_empty() && first_valid.is_zero() {
                first_valid = elapsed;
            }
            if label == "无匹配" {
                assert!(hits.is_empty(), "无匹配查询应返回空结果");
            }
            if label == "稀有词" {
                assert_eq!(hits.len(), 1, "稀有词应只命中一篇");
                assert_eq!(hits[0].title, "note-073421");
            }
            assert!(
                !hits
                    .iter()
                    .any(|hit| hit.relative.starts_with(".obsidian")),
                "搜索结果不应包含排除目录"
            );
        }
        println!(
            "搜索-{label}「{query}」：命中 {count} 篇；完整扫描中位数 {:.1} ms，P95 {:.1} ms（首次命中 {:.1} ms）",
            median(&samples).as_secs_f64() * 1000.,
            p95(&samples).as_secs_f64() * 1000.,
            first_valid.as_secs_f64() * 1000.,
        );
    }

    let mut samples = Vec::new();
    for query in ["性", "性能", "性能优", "性能优化", "性能优化x"] {
        let started = Instant::now();
        let hits = search_vault(vault, notes, query);
        samples.push(started.elapsed());
        if query == "性能优化x" {
            assert!(hits.is_empty(), "连续改词的最后一次查询应无结果");
        }
    }
    println!(
        "搜索-连续改词（5 次）：中位数 {:.1} ms，P95 {:.1} ms",
        median(&samples).as_secs_f64() * 1000.,
        p95(&samples).as_secs_f64() * 1000.,
    );
}

fn verify_mutations(vault: &VaultRoot, root: &std::path::Path) {
    let created = root.join("folder-000/bench-temp.md");
    fs::write(&created, "# bench-temp\n\n临时笔记内容。\n").expect("写入临时笔记");
    let listing = scan_vault(vault).expect("重新扫描");
    let library = LibraryIndex::from_vault(vault, &listing);
    assert_eq!(listing.notes().count(), NOTE_COUNT + 1);
    assert_eq!(library.notes().count(), NOTE_COUNT + 1);
    assert!(library.note(std::path::Path::new("folder-000/bench-temp.md")).is_some());

    let renamed = root.join("folder-000/bench-renamed.md");
    fs::rename(&created, &renamed).expect("重命名临时笔记");
    let listing = scan_vault(vault).expect("重命名后重新扫描");
    let library = LibraryIndex::from_vault(vault, &listing);
    assert!(library.note(std::path::Path::new("folder-000/bench-temp.md")).is_none());
    assert!(library.note(std::path::Path::new("folder-000/bench-renamed.md")).is_some());

    fs::remove_file(&renamed).expect("删除临时笔记");
    let listing = scan_vault(vault).expect("删除后重新扫描");
    let library = LibraryIndex::from_vault(vault, &listing);
    assert_eq!(listing.notes().count(), NOTE_COUNT);
    assert_eq!(library.notes().count(), NOTE_COUNT);
    println!(
        "增删改一致性：通过（新增后 {0} 篇，重命名后可查到新路径，删除后回到 {1} 篇）",
        NOTE_COUNT + 1,
        NOTE_COUNT
    );
}

fn median(samples: &[Duration]) -> Duration {
    let mut sorted = samples.to_vec();
    sorted.sort();
    sorted[sorted.len() / 2]
}

fn p95(samples: &[Duration]) -> Duration {
    let mut sorted = samples.to_vec();
    sorted.sort();
    let index = (sorted.len() * 95).div_ceil(100).saturating_sub(1);
    sorted[index.min(sorted.len() - 1)]
}

fn current_rss_mb() -> f64 {
    let pid = std::process::id().to_string();
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &pid])
        .output()
        .ok();
    let kilobytes = output
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|text| text.trim().parse::<f64>().ok())
        .unwrap_or(0.0);
    kilobytes / 1024.0
}
