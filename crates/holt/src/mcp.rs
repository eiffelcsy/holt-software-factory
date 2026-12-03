//! Minimal stdio MCP, mapped to the same local API as every other client.
use anyhow::Result;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
pub fn run() -> Result<()> {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let Ok(req) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = req["id"].clone();
        if id.is_null() {
            continue;
        }
        let result = match req["method"].as_str().unwrap_or("") {
            "initialize" => Ok(
                json!({"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"holt","version":env!("CARGO_PKG_VERSION")}}),
            ),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(
                json!({"tools":(["status","projects","items","item","ready","report","usage","digest","new_item"].iter().map(|name|json!({"name":name,"description":format!("Holt {name}"),"inputSchema":{"type":"object","properties":{"project":{"type":"string"},"id":{"type":"string"},"title":{"type":"string"}},"additionalProperties":true}})).collect::<Vec<_>>())}),
            ),
            "tools/call" => {
                let name = req["params"]["name"].as_str().unwrap_or("");
                if [
                    "status", "projects", "items", "item", "ready", "report", "usage", "digest",
                    "new_item",
                ]
                .contains(&name)
                {
                    crate::api::call(name, req["params"]["arguments"].clone())
                        .map(|v| json!({"content":[{"type":"text","text":v.to_string()}]}))
                } else {
                    Err(anyhow::anyhow!("unsupported tool"))
                }
            }
            _ => Err(anyhow::anyhow!("method not found")),
        };
        let response = match result {
            Ok(v) => json!({"jsonrpc":"2.0","id":id,"result":v}),
            Err(e) => {
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32603,"message":e.to_string()}})
            }
        };
        writeln!(out, "{response}")?;
        out.flush()?;
    }
    Ok(())
}
