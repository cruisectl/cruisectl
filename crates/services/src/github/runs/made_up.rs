//! Runs and jobs as GitHub gives them, for tests.

use serde_json::{Value, json};

/// A run of the repo itself on `main`, as GitHub describes it.
pub fn run(id: u64, status: &str, conclusion: Option<&str>) -> Value {
    json!({
        "id": id,
        "name": "CI",
        "path": ".github/workflows/ci.yml",
        "workflow_id": 7,
        "head_branch": "main",
        "head_sha": format!("c0{id}"),
        "run_attempt": 1,
        "event": "push",
        "status": status,
        "conclusion": conclusion,
        "html_url": format!("https://github.com/shop/pay/actions/runs/{id}"),
        "created_at": "2026-12-24T10:00:00Z",
        "run_started_at": "2026-12-24T10:00:00Z",
        "updated_at": "2026-12-24T10:05:00Z",
        "repository": {"id": 1, "full_name": "shop/pay"},
        "head_repository": {"id": 1, "full_name": "shop/pay"},
    })
}

pub fn passed(id: u64) -> Value {
    run(id, "completed", Some("success"))
}

pub fn failed(id: u64) -> Value {
    run(id, "completed", Some("failure"))
}

pub fn running(id: u64) -> Value {
    run(id, "in_progress", None)
}

pub fn waiting(id: u64) -> Value {
    run(id, "waiting", None)
}

/// The run with these fields instead of its own.
pub fn with(mut run: Value, fields: Value) -> Value {
    let Value::Object(fields) = fields else {
        panic!("no fields")
    };
    for (name, value) in fields {
        run[name] = value;
    }
    run
}

pub fn job(id: u64, name: &str, status: &str, conclusion: Option<&str>) -> Value {
    json!({
        "id": id,
        "name": name,
        "run_attempt": 1,
        "status": status,
        "conclusion": conclusion,
        "started_at": "2026-12-24T10:00:10Z",
        "completed_at": conclusion.map(|_| "2026-12-24T10:02:20Z"),
        "steps": [{"number": 1, "name": "Check out", "status": status, "conclusion": conclusion}],
    })
}
