use criterion::{BenchmarkId, Criterion, black_box, criterion_group, criterion_main};
use oximd_convert::{
    benchmark_apply_basic_table_heuristics_for_perf, benchmark_classify_block_native_for_perf,
};
use oximd_core::StructuredBlockRecord;

fn bench_classify_block_native(c: &mut Criterion) {
    let paragraph_lines = vec![
        "The company reported consolidated revenue growth across the reporting period despite margin pressure.".to_string(),
    ];
    let heading_lines = vec![
        "2. Non-Institutions".to_string(),
        "Shareholding Pattern".to_string(),
    ];
    let tableish_lines = vec![
        "ii) Overseas".to_string(),
        "750000   -   750000   4.72   700000   -   700000   4.41   -0.31".to_string(),
    ];

    let samples = vec![
        (
            "paragraph",
            paragraph_lines.join(" "),
            paragraph_lines,
            vec![11.0],
        ),
        (
            "heading",
            heading_lines.join(" "),
            heading_lines,
            vec![14.0, 14.0],
        ),
        (
            "tableish",
            tableish_lines.join(" "),
            tableish_lines,
            vec![11.0, 11.0],
        ),
    ];

    let mut group = c.benchmark_group("classify_block_native");
    for (name, text, raw_lines, line_sizes) in &samples {
        group.bench_with_input(
            BenchmarkId::from_parameter(name),
            &(text, raw_lines, line_sizes),
            |b, (text, raw_lines, line_sizes)| {
                b.iter(|| {
                    black_box(benchmark_classify_block_native_for_perf(
                        black_box(text.as_str()),
                        black_box(raw_lines.as_slice()),
                        black_box(line_sizes.as_slice()),
                    ))
                });
            },
        );
    }
    group.finish();
}

fn bench_apply_basic_table_heuristics(c: &mut Criterion) {
    let page = vec![
        StructuredBlockRecord {
            index: 0,
            text: "Quarterly highlights".to_string(),
            raw_lines: vec!["Quarterly highlights".to_string()],
            line_sizes: vec![14.0],
            lines: Vec::new(),
            bbox: Some((10.0, 10.0, 180.0, 30.0)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        },
        StructuredBlockRecord {
            index: 1,
            text: "Region Units Delta Revenue".to_string(),
            raw_lines: vec![
                "Region   Units   Delta   Revenue".to_string(),
                "West   95   -3.8   124000".to_string(),
                "Central   42100   +205.0   980000".to_string(),
            ],
            line_sizes: vec![11.0, 11.0, 11.0],
            lines: Vec::new(),
            bbox: Some((10.0, 40.0, 260.0, 120.0)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        },
        StructuredBlockRecord {
            index: 2,
            text: "Notes follow below.".to_string(),
            raw_lines: vec!["Notes follow below.".to_string()],
            line_sizes: vec![11.0],
            lines: Vec::new(),
            bbox: Some((10.0, 140.0, 220.0, 160.0)),
            table_grid: None,
            table_type: None,
            table_score: 0.0,
            semantic_role: None,
        },
    ];

    c.bench_function("apply_basic_table_heuristics_to_page/gap_table_page", |b| {
        b.iter(|| {
            black_box(benchmark_apply_basic_table_heuristics_for_perf(black_box(
                page.as_slice(),
            )))
        })
    });
}

criterion_group!(
    benches,
    bench_classify_block_native,
    bench_apply_basic_table_heuristics
);
criterion_main!(benches);
