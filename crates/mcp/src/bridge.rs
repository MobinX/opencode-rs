//! Register MCP server tools as native OpenCode tools.

use crate::client::Client;
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Tool};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::Mutex;

pub struct McpTool {
    client: Arc<Mutex<Client>>,
    name: String,
    description: String,
    input: Value,
}

impl McpTool {
    pub fn new(client: Arc<Mutex<Client>>, name: String, description: String, input: Value) -> Self {
        Self {
            client,
            name,
            description,
            input,
        }
    }
}

#[async_trait]
impl Tool for McpTool {
    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> String {
        self.description.clone()
    }

    fn input(&self) -> Value {
        self.input.clone()
    }

    async fn execute(&self, args: Value) -> Result<String, Error> {
        let mut client = self.client.lock().await;
        client
            .call_tool(&self.name, args)
            .await
            .map_err(|error| Error::ToolFailure(error.to_string()))
    }
}

/// Turn every tool advertised by an MCP server into a native `Tool`.
pub async fn register_tools(client: Client) -> Result<Vec<Arc<dyn Tool>>, crate::client::Error> {
    let shared = Arc::new(Mutex::new(client));
    let tools = shared.lock().await.list_tools().await?;
    Ok(tools
        .into_iter()
        .map(|tool| {
            Arc::new(McpTool::new(
                shared.clone(),
                tool.name,
                tool.description,
                tool.input_schema,
            )) as Arc<dyn Tool>
        })
        .collect())
}
