-- Sample Server-Driven UI Panel Plugin (sandboxed Luau)
-- Demonstrates card, stat, list, badge, button, markdown blocks + KV counter persistence.

local KV_ACTION_COUNT = "panel_action_count"
local KV_TURN_COUNT = "observed_turn_count"
local KV_LAST_ACTION = "last_action_id"

kumo.on("on_turn_end", { priority = 50 }, function(_payload)
    local turns = tonumber(kumo.kv.get(KV_TURN_COUNT)) or 0
    kumo.kv.set(KV_TURN_COUNT, turns + 1)
    return { action = "continue" }
end)

kumo.ui.register_panel("sample-status", "KumoBot Status Overview", function(action)
    local action_count = tonumber(kumo.kv.get(KV_ACTION_COUNT)) or 0
    local turn_count = tonumber(kumo.kv.get(KV_TURN_COUNT)) or 0
    local last_action = kumo.kv.get(KV_LAST_ACTION) or "initial_render"

    if type(action) == "table" and type(action.action_id) == "string" then
        if action.action_id == "increment" then
            action_count = action_count + 1
            kumo.kv.set(KV_ACTION_COUNT, action_count)
            last_action = "increment"
            kumo.kv.set(KV_LAST_ACTION, last_action)
        elseif action.action_id == "reset" then
            action_count = 0
            kumo.kv.set(KV_ACTION_COUNT, 0)
            last_action = "reset"
            kumo.kv.set(KV_LAST_ACTION, last_action)
        else
            last_action = action.action_id
            kumo.kv.set(KV_LAST_ACTION, last_action)
        end
    end

    local status_tone = "success"
    local status_label = "Healthy (Sandboxed Luau)"
    if action_count > 0 then
        status_tone = "info"
        status_label = "Interactive (" .. tostring(action_count) .. " clicks)"
    end

    return {
        title = "KumoBot Status Overview",
        blocks = {
            {
                type = "card",
                title = "Runtime Telemetry",
                subtitle = "Persisted inside plugin-isolated SQLite KV",
                children = {
                    {
                        type = "badge",
                        label = status_label,
                        tone = status_tone,
                    },
                    {
                        type = "stat",
                        label = "Interactive Counter",
                        value = tostring(action_count),
                        hint = "Last action: " .. tostring(last_action),
                        tone = "info",
                    },
                    {
                        type = "stat",
                        label = "Observed Agent Turns",
                        value = tostring(turn_count),
                        hint = "Incremented via on_turn_end hook",
                        tone = "success",
                    },
                },
            },
            {
                type = "card",
                title = "Sandbox Guardrails",
                subtitle = "Capabilities declared in kumo.toml",
                children = {
                    {
                        type = "list",
                        ordered = false,
                        items = {
                            "Isolated mlua (Luau) VM per plugin actor",
                            "Memory cap: 16 MB | CPU interrupt: 500 ms/call",
                            "Scoped KV storage: read_write (no network or secrets)",
                        },
                    },
                    {
                        type = "markdown",
                        content = "**Tip:** Click **Increment Counter** below to persist state in `kumo.kv` and broadcast an updated `UiPanel` over WebSocket.",
                    },
                },
            },
            {
                type = "button",
                action_id = "increment",
                label = "Increment Counter",
                tone = "info",
                payload = { source = "sample-status-panel" },
            },
            {
                type = "button",
                action_id = "reset",
                label = "Reset Counter",
                tone = "neutral",
                payload = { source = "sample-status-panel" },
            },
        },
    }
end)

kumo.log.info("sample-status-panel plugin initialized")
