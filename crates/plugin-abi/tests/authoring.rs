//! End-to-end checks for the `Plugin.define({ id, setup(ctx) })` authoring
//! surface and disposer semantics.

use opencode_plugin_abi::domains::{
    PermissionEffect, PermissionEvaluation, RpcDefinition, RpcEvent, RpcMethod,
    WorktreeCreateInput, WorktreeDefinition, WorktreeResult,
};
use opencode_plugin_abi::tool::{ExecuteAfter, ExecuteBefore, ToolContext, ToolInfo, ToolResult};
use opencode_plugin_abi::{
    block_on, define, Cleanup, Context, Definition, Error, Host, Plugin, ToolOptions,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

#[test]
fn define_registers_every_domain_with_ts_shaped_names() {
    let plugin = define(Definition::new("opencode.plugin.demo", |ctx: &mut Context| {
        Box::pin(async move {
            // Tool editor: add a tool with an output schema and options.
            ctx.tool.transform(|editor| {
                editor.add(
                    ToolInfo::new("echo", "Echo text", json!({"type": "object"}), |args, _| {
                        Ok(ToolResult::output(args))
                    })
                    .output(json!({"type": "string"}))
                    .options(ToolOptions {
                        codemode: Some(true),
                        ..ToolOptions::default()
                    }),
                );
            });
            // Provider/model transforms + reload.
            ctx.provider.transform(|editor| {
                editor.add(json!({"id": "demo", "name": "Demo"}), vec![json!({"id": "m", "providerID": "demo"})], None);
            });
            ctx.model.transform(|editor| {
                editor.models.push(json!({"id": "m", "providerID": "demo"}));
            });
            // Permission evaluation hook.
            ctx.permission
                .hook("evaluate", |evaluation: &mut PermissionEvaluation| {
                    if evaluation.action == "shell" {
                        evaluation.effect = PermissionEffect::Deny;
                    }
                    Ok(())
                })?;
            // Storage, RPC, worktree, events and TUI slots/components.
            ctx.storage.set("greeting", json!("hello"))?;
            ctx.rpc.register(
                RpcDefinition::define(
                    "demo",
                    BTreeMap::from([(
                        "ping".into(),
                        RpcMethod {
                            input: json!({"type": "object"}),
                            output: json!({"type": "string"}),
                            errors: BTreeMap::new(),
                        },
                    )]),
                    BTreeMap::from([("pong".into(), RpcEvent { schema: json!({}) })]),
                )?,
                BTreeMap::from([(
                    "ping".into(),
                    Arc::new(|_, _| Ok(Value::String("pong".into())))
                        as opencode_plugin_abi::domains::RpcHandler,
                )]),
            )?;
            ctx.worktree.transform(|editor| {
                editor.add(WorktreeDefinition {
                    id: "demo".into(),
                    create: Arc::new(|input: WorktreeCreateInput| {
                        Ok(WorktreeResult {
                            directory: format!("{}/{}", input.source_directory, "demo"),
                        })
                    }),
                    remove: Arc::new(|_| Ok(())),
                    list: Arc::new(|_| Ok(vec![])),
                });
            });
            ctx.event.subscribe(&["session.updated"]);
            let _slot = ctx.tui.claim(
                opencode_plugin_abi::domains::Placement::append("prompt.footer"),
                |_| Ok(opencode_plugin_abi::domains::Render::Hide),
            );
            let _fence = ctx.tui.code_block("latex", |_| {
                Ok(opencode_plugin_abi::domains::Fenced::Keep)
            });
            Ok(Cleanup::none())
        })
    }));

    let mut host = Host::new();
    host.try_load(plugin).unwrap();
    assert_eq!(host.ids(), vec!["opencode.plugin.demo"]);
    assert_eq!(host.list()[0].name, "opencode.plugin.demo");

    let context = host.context();
    assert_eq!(context.options.len(), 0);
    assert!(context.tool.get("echo").is_some());
    assert_eq!(context.provider.get("demo").unwrap().provider["name"], json!("Demo"));
    assert_eq!(context.model.list(Some("demo")).len(), 1);
    assert_eq!(context.storage.get("greeting"), Some(json!("hello")));
    assert_eq!(context.rpc.call("demo.ping", json!({})).unwrap(), json!("pong"));
    assert_eq!(
        context
            .worktree
            .create(WorktreeCreateInput {
                source_directory: "/src".into(),
                directory: "/dst".into(),
                branch: None,
            })
            .unwrap()
            .directory,
        "/src/demo"
    );
    assert_eq!(context.tui.resolve("prompt.footer").len(), 1);
    assert!(context.tui.render_code_block(&opencode_plugin_abi::domains::Fence {
        key: "k".into(),
        language: "latex".into(),
        width: 80,
        source: "x".into(),
    }).is_some());

    let result = block_on(
        host.registry()
            .execute_with_context("echo", json!({"text": "hi"}), ToolContext::default()),
    )
    .unwrap();
    assert_eq!(result.output, Some(json!({"text": "hi"})));

    let error = context
        .permission
        .assert(opencode_plugin_abi::domains::AssertInput {
            session_id: "s".into(),
            action: "shell".into(),
            ..Default::default()
        });
    assert!(matches!(error, Err(Error::PermissionDenied(_))));

    host.unload_blocking("opencode.plugin.demo").unwrap();
    assert!(host.ids().is_empty());
    assert!(host.context().tool.get("echo").is_none());
    assert_eq!(host.context().event.subscriber_count(), 0);
    assert_eq!(host.context().tui.resolve("prompt.footer").len(), 0);
}

#[test]
fn tool_hooks_signal_and_progress_survive_reload() {
    let mut host = Host::new();
    let before_calls = Arc::new(AtomicU64::new(0));
    let after_calls = Arc::new(AtomicU64::new(0));
    let before = before_calls.clone();
    let after = after_calls.clone();
    host.try_load(Definition::with_cleanup("hooks", move |ctx| {
        ctx.tool.transform(|editor| {
            editor.add(ToolInfo::new("work", "work", json!({}), |args, context| {
                let count = args.get("count").and_then(Value::as_u64).unwrap_or(1);
                for index in 0..count {
                    context.progress.update(json!({"step": index}))?;
                    if context.signal.aborted() {
                        return Err(Error::Interrupted("stopped".into()));
                    }
                }
                Ok(ToolResult::text("done"))
            }));
        });
        ctx.tool.hook("execute.before", move |event: &ExecuteBefore| {
            assert_eq!(event.tool, "work");
            Ok(())
        })?;
        ctx.tool.hook_after(move |_event: &ExecuteAfter| {
            // After hooks run for completed calls and for failures.
            Ok(())
        });
        let before = before.clone();
        let after = after.clone();
        // Count hook invocations through extra callbacks.
        ctx.tool.hook("execute.before", move |_| {
            before.fetch_add(1, Ordering::Relaxed);
            Ok(())
        })?;
        ctx.tool.hook("execute.before", move |_| {
            after.fetch_add(1, Ordering::Relaxed);
            Ok(())
        })?;
        Ok(Cleanup::none())
    }))
    .unwrap();

    let registry = host.registry();
    let context = ToolContext::new("session", "call");
    context.progress.update(json!({"step": 0})).unwrap();
    let result = block_on(registry.execute_with_context("work", json!({"count": 2}), context)).unwrap();
    assert_eq!(result.into_text(), "done");
    assert_eq!(before_calls.load(Ordering::Relaxed), 1);
    assert_eq!(after_calls.load(Ordering::Relaxed), 1);

    let signal_context = ToolContext::new("session", "call");
    signal_context.signal.cancel();
    assert!(block_on(registry.execute_with_context(
        "work",
        json!({"count": 2}),
        signal_context
    ))
    .is_err());

    host.reload_blocking("hooks").unwrap();
    assert!(host.context().tool.get("work").is_some());
    host.unload_blocking("hooks").unwrap();
    assert!(!host.ids().iter().any(|id| *id == "hooks"));
}

#[test]
fn legend_plugin_trait_remains_compatible() {
    struct Legacy;
    impl Plugin for Legacy {
        fn id(&self) -> &str {
            "legacy"
        }
        fn name(&self) -> &str {
            "Legacy Plugin"
        }
        fn register(&self, registry: &mut opencode_plugin_abi::Registry) {
            registry.register_info(ToolInfo::new("legacy.tool", "legacy", json!({}), |_, _| {
                Ok(ToolResult::text("ok"))
            }));
        }
    }
    let mut host = Host::new();
    host.load(Box::new(Legacy));
    assert_eq!(host.ids(), vec!["legacy"]);
    assert_eq!(host.list()[0].name, "Legacy Plugin");
    assert!(host.context().tool.get("legacy.tool").is_some());
}
