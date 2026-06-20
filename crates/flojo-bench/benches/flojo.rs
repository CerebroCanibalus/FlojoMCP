use std::time::Duration;

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use flojo_mcp::prelude::*;
use rmcp::model::ReadResourceResult;
use serde_json::json;
use tokio::runtime::Runtime;

// ---------------------------------------------------------------------------
// Benchmark server
// ---------------------------------------------------------------------------

#[flojo_mcp(name = "bench-server", version = "1.0.0")]
struct BenchServer;

#[tool(description = "Add two numbers")]
async fn add(a: f64, b: f64) -> Result<f64, ToolError> {
    Ok(a + b)
}

#[tool(description = "Echo input")]
async fn echo(msg: String) -> Result<String, ToolError> {
    Ok(msg)
}

#[tool(description = "Increment a counter")]
async fn inc(ctx: &Context, amount: i64) -> Result<i64, ToolError> {
    let current: i64 = ctx.state().get("counter").await?.unwrap_or(0);
    ctx.state().set("counter", current + amount).await?;
    Ok(current + amount)
}

#[tool(description = "Simulate I/O-bound work")]
async fn fetch(delay_ms: u64) -> Result<String, ToolError> {
    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
    Ok("done".to_string())
}

#[resource(uri = "calc://result/{id}", name = "Cached calculation")]
async fn calc_resource(uri: String) -> Result<ReadResourceResult, ToolError> {
    let id = uri.strip_prefix("calc://result/").unwrap_or(&uri);
    Ok(text_resource(format!("Result for {id}"), uri))
}

#[prompt(name = "help", description = "Help message")]
async fn help(topic: String) -> Result<Vec<rmcp::model::PromptMessage>, ToolError> {
    Ok(vec![rmcp::model::PromptMessage::new_text(
        rmcp::model::PromptMessageRole::Assistant,
        format!("Help about {topic}"),
    )])
}

// ---------------------------------------------------------------------------
// Latency benchmarks
// ---------------------------------------------------------------------------

fn bench_tool_call_simple(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let tester = FlojoTester::new(BenchServer::new());
    c.bench_function("tool/add", |b| {
        b.iter(|| {
            rt.block_on(
                tester.call("add", json!({"a": black_box(1.0), "b": black_box(2.0)})),
            )
        })
    });
}

fn bench_tool_call_string(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let tester = FlojoTester::new(BenchServer::new());
    let msg = "hello world".repeat(20);
    c.bench_function("tool/echo_short", |b| {
        b.iter(|| {
            rt.block_on(tester.call("echo", json!({"msg": black_box(&msg)})))
        })
    });
}

fn bench_tool_call_with_state(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let tester = FlojoTester::new(BenchServer::new());
    c.bench_function("tool/inc_state", |b| {
        b.iter(|| {
            rt.block_on(tester.call("inc", json!({"amount": black_box(1)})))
        })
    });
}

fn bench_tool_call_with_delay_1ms(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let tester = FlojoTester::new(BenchServer::new());
    c.bench_function("tool/fetch_1ms", |b| {
        b.iter(|| {
            rt.block_on(tester.call("fetch", json!({"delay_ms": 1})))
        })
    });
}

fn bench_tool_call_with_delay_10ms(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let tester = FlojoTester::new(BenchServer::new());
    c.bench_function("tool/fetch_10ms", |b| {
        b.iter(|| {
            rt.block_on(tester.call("fetch", json!({"delay_ms": 10})))
        })
    });
}

fn bench_list_tools(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let tester = FlojoTester::new(BenchServer::new());
    c.bench_function("tools/list", |b| {
        b.iter(|| rt.block_on(tester.list_tools()))
    });
}

fn bench_list_resources(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let tester = FlojoTester::new(BenchServer::new());
    c.bench_function("resources/list", |b| {
        b.iter(|| rt.block_on(tester.list_resources()))
    });
}

fn bench_read_resource(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let tester = FlojoTester::new(BenchServer::new());
    c.bench_function("resource/read", |b| {
        b.iter(|| {
            rt.block_on(tester.read_resource(black_box("calc://result/42")))
        })
    });
}

fn bench_list_prompts(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let tester = FlojoTester::new(BenchServer::new());
    c.bench_function("prompts/list", |b| {
        b.iter(|| rt.block_on(tester.list_prompts()))
    });
}

fn bench_get_prompt(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let tester = FlojoTester::new(BenchServer::new());
    c.bench_function("prompt/get", |b| {
        b.iter(|| {
            rt.block_on(
                tester.get_prompt_text("help", json!({"topic": black_box("math")})),
            )
        })
    });
}

// ---------------------------------------------------------------------------
// Throughput
// ---------------------------------------------------------------------------

fn bench_throughput_sequential(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let tester = FlojoTester::new(BenchServer::new());
    c.bench_function("throughput/seq_1000_add", |b| {
        b.iter(|| {
            rt.block_on(async {
                for _ in 0..1000u64 {
                    tester
                        .call("add", json!({"a": 1.0, "b": 2.0}))
                        .await
                        .unwrap();
                }
            })
        })
    });
}

// ---------------------------------------------------------------------------
// First call (includes init + register overhead)
// ---------------------------------------------------------------------------

fn bench_first_call(c: &mut Criterion) {
    c.bench_function("first_call/add", |b| {
        b.iter_with_setup(
            || {
                let rt = Runtime::new().unwrap();
                let tester = FlojoTester::new(BenchServer::new());
                (rt, tester)
            },
            |(rt, tester)| {
                rt.block_on(tester.call("add", json!({"a": 1.0, "b": 2.0})))
            },
        )
    });
}

// ---------------------------------------------------------------------------
// Groups
// ---------------------------------------------------------------------------

criterion_group! {
    name = latency;
    config = Criterion::default()
        .measurement_time(Duration::from_secs(10))
        .warm_up_time(Duration::from_secs(3));
    targets =
        bench_tool_call_simple,
        bench_tool_call_string,
        bench_tool_call_with_state,
        bench_tool_call_with_delay_1ms,
        bench_tool_call_with_delay_10ms,
        bench_list_tools,
        bench_list_resources,
        bench_read_resource,
        bench_list_prompts,
        bench_get_prompt,
}

criterion_group! {
    name = throughput;
    config = Criterion::default()
        .measurement_time(Duration::from_secs(20))
        .warm_up_time(Duration::from_secs(5));
    targets =
        bench_throughput_sequential,
        bench_first_call,
}

criterion_main!(latency, throughput);
