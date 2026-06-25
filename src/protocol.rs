// Copyright 2026 The IKMCP Authors.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use crate::paths::Paths;

pub type ToolHandler = fn(&Paths, serde_json::Value) -> Result<serde_json::Value, String>;
pub type ResourceReader = fn(&Paths, &str) -> Result<String, String>;
pub type PromptHandler = fn(&Paths, serde_json::Value) -> Result<serde_json::Value, String>;

pub struct Tool {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub handler: ToolHandler,
}

pub struct Resource {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
    pub reader: ResourceReader,
}

pub struct Prompt {
    pub name: String,
    pub description: String,
    pub arguments: Vec<serde_json::Value>, // [{name, description, required}]
    pub handler: PromptHandler,
}

pub struct Server {
    pub name: String,
    pub version: String,
    tools: HashMap<String, Tool>,
    resources: Vec<Resource>,
    resource_providers: Vec<fn(&Paths) -> Vec<Resource>>,
    prompts: HashMap<String, Prompt>,
}

impl Server {
    pub fn new(name: &str, version: &str) -> Self {
        Self {
            name: name.to_string(),
            version: version.to_string(),
            tools: HashMap::new(),
            resources: Vec::new(),
            resource_providers: Vec::new(),
            prompts: HashMap::new(),
        }
    }

    pub fn register_tool(&mut self, name: &str, description: &str, schema: serde_json::Value, handler: ToolHandler) {
        self.tools.insert(name.to_string(), Tool {
            name: name.to_string(),
            description: description.to_string(),
            input_schema: schema,
            handler,
        });
    }

    pub fn register_prompt(&mut self, name: &str, description: &str, arguments: Vec<serde_json::Value>, handler: PromptHandler) {
        self.prompts.insert(name.to_string(), Prompt {
            name: name.to_string(),
            description: description.to_string(),
            arguments,
            handler,
        });
    }

    pub fn add_resource(&mut self, uri: &str, name: &str, description: &str, mime_type: &str, reader: ResourceReader) {
        self.resources.push(Resource {
            uri: uri.to_string(),
            name: name.to_string(),
            description: description.to_string(),
            mime_type: mime_type.to_string(),
            reader,
        });
    }

    pub fn register_resource_provider(&mut self, provider: fn(&Paths) -> Vec<Resource>) {
        self.resource_providers.push(provider);
    }



    fn get_all_resources_resolved(&self, paths: &Paths) -> Vec<Resource> {
        let mut out = Vec::new();
        for r in &self.resources {
            out.push(Resource {
                uri: r.uri.clone(),
                name: r.name.clone(),
                description: r.description.clone(),
                mime_type: r.mime_type.clone(),
                reader: r.reader,
            });
        }
        for provider in &self.resource_providers {
            out.extend(provider(paths));
        }
        out
    }

    pub fn handle_method(&self, paths: &Paths, method: &str, params: serde_json::Value) -> Result<serde_json::Value, (i32, String)> {
        match method {
            "initialize" => {
                let client_ver = params.get("protocolVersion").and_then(|v| v.as_str()).unwrap_or("2024-11-05");
                Ok(serde_json::json!({
                    "protocolVersion": client_ver,
                    "capabilities": {
                        "tools": {},
                        "resources": {},
                        "prompts": {}
                    },
                    "serverInfo": {
                        "name": self.name,
                        "version": self.version
                    },
                    "instructions": "Expert knowledge and a live build/simulate loop for the ik language (ik8b/ik8bvm AVR toolchain). Start with ik_overview, then ik_stdlib_list / ik_reference, and use ik_compile / ik_simulate to verify generated code against the real compiler."
                }))
            }
            "ping" => Ok(serde_json::json!({})),
            "tools/list" => {
                let mut tools_list = Vec::new();
                for t in self.tools.values() {
                    tools_list.push(serde_json::json!({
                        "name": t.name,
                        "description": t.description,
                        "inputSchema": t.input_schema
                    }));
                }
                // Sort tools by name for consistent testing
                tools_list.sort_by(|a, b| a["name"].as_str().unwrap().cmp(b["name"].as_str().unwrap()));
                Ok(serde_json::json!({ "tools": tools_list }))
            }
            "tools/call" => {
                let name = params.get("name").and_then(|n| n.as_str()).ok_or((-32602, "Missing parameter 'name'".to_string()))?;
                let args = params.get("arguments").cloned().unwrap_or_else(|| serde_json::json!({}));
                let tool = self.tools.get(name).ok_or((-32602, format!("unknown tool: {}", name)))?;
                
                let res = (tool.handler)(paths, args);
                match res {
                    Ok(val) => {
                        let text = if val.is_string() {
                            val.as_str().unwrap().to_string()
                        } else {
                            serde_json::to_string_pretty(&val).unwrap_or_default()
                        };
                        Ok(serde_json::json!({
                            "content": [{ "type": "text", "text": text }],
                            "isError": false
                        }))
                    }
                    Err(e) => {
                        eprintln!("[ikmcp] tool error: {} {:?}", name, e);
                        Ok(serde_json::json!({
                            "content": [{ "type": "text", "text": format!("Error: {}", e) }],
                            "isError": true
                        }))
                    }
                }
            }
            "resources/list" => {
                let resolved = self.get_all_resources_resolved(paths);
                let mut list = Vec::new();
                for r in resolved {
                    list.push(serde_json::json!({
                        "uri": r.uri,
                        "name": r.name,
                        "description": r.description,
                        "mimeType": r.mime_type
                    }));
                }
                Ok(serde_json::json!({ "resources": list }))
            }
            "resources/templates/list" => {
                Ok(serde_json::json!({ "resourceTemplates": [] }))
            }
            "resources/read" => {
                let uri = params.get("uri").and_then(|u| u.as_str()).ok_or((-32602, "Missing parameter 'uri'".to_string()))?;
                let resolved = self.get_all_resources_resolved(paths);
                let resource = resolved.iter().find(|r| r.uri == uri).ok_or((-32602, format!("unknown resource: {}", uri)))?;
                
                let content = (resource.reader)(paths, uri).map_err(|e| (-32603, format!("failed to read {}: {}", uri, e)))?;
                Ok(serde_json::json!({
                    "contents": [{
                        "uri": uri,
                        "mimeType": resource.mime_type,
                        "text": content
                    }]
                }))
            }
            "prompts/list" => {
                let mut list = Vec::new();
                for p in self.prompts.values() {
                    list.push(serde_json::json!({
                        "name": p.name,
                        "description": p.description,
                        "arguments": p.arguments
                    }));
                }
                list.sort_by(|a, b| a["name"].as_str().unwrap().cmp(b["name"].as_str().unwrap()));
                Ok(serde_json::json!({ "prompts": list }))
            }
            "prompts/get" => {
                let name = params.get("name").and_then(|n| n.as_str()).ok_or((-32602, "Missing parameter 'name'".to_string()))?;
                let args = params.get("arguments").cloned().unwrap_or_else(|| serde_json::json!({}));
                let prompt = self.prompts.get(name).ok_or((-32602, format!("unknown prompt: {}", name)))?;
                
                let res = (prompt.handler)(paths, args).map_err(|e| (-32603, format!("prompt '{}' failed: {}", name, e)))?;
                Ok(res)
            }
            _ => Err((-32601, format!("Method not found: {}", method))),
        }
    }

    pub fn serve_forever(&self, paths: &Paths) {
        let stdin = io::stdin();
        let mut stdin_lock = stdin.lock();
        let mut line = String::new();

        eprintln!("[ikmcp] {} {} ready on stdio", self.name, self.version);

        while let Ok(n) = stdin_lock.read_line(&mut line) {
            if n == 0 {
                break;
            }
            let raw = line.trim();
            if !raw.is_empty() {
                if let Ok(msg) = serde_json::from_str::<serde_json::Value>(raw) {
                    self.dispatch(paths, msg);
                } else {
                    eprintln!("[ikmcp] bad JSON: {}", raw);
                }
            }
            line.clear();
        }
    }

    fn dispatch(&self, paths: &Paths, msg: serde_json::Value) {
        let mid = msg.get("id").cloned();
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(serde_json::Value::Null);
        let is_notification = mid.is_none();

        let result = self.handle_method(paths, method, params);

        if !is_notification {
            let mut response = serde_json::Map::new();
            response.insert("jsonrpc".to_string(), serde_json::Value::String("2.0".to_string()));
            response.insert("id".to_string(), mid.unwrap_or(serde_json::Value::Null));

            match result {
                Ok(res) => {
                    response.insert("result".to_string(), res);
                }
                Err((code, message)) => {
                    let error = serde_json::json!({
                        "code": code,
                        "message": message
                    });
                    response.insert("error".to_string(), error);
                }
            }

            if let Ok(raw_resp) = serde_json::to_string(&response) {
                println!("{}", raw_resp);
                io::stdout().flush().unwrap();
            }
        }
    }
}
