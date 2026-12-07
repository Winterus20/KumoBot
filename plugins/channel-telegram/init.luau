-- KumoBot Telegram Channel Plugin (sandboxed Luau)
-- Uses {{secret:telegram_bot_token}} strictly at the kumo.http.request host boundary.

local TELEGRAM_BASE_URL = "https://api.telegram.org/bot{{secret:telegram_bot_token}}"

local KV_OFFSET = "telegram_update_offset"
local KV_LAST_CHAT_ID = "telegram_last_chat_id"

-- Minimal RFC 8259 JSON decoder for parsing Telegram Bot API responses inside the Luau sandbox.
local json_decode
do
    local function skip_ws(str, pos)
        local _, next_pos = string.find(str, "^[ \t\r\n]*", pos)
        return (next_pos or (pos - 1)) + 1
    end

    local parse_value

    local function decode_unicode_escape(hex4)
        local code = tonumber(hex4, 16)
        if not code then
            return ""
        end
        if utf8 and utf8.char then
            local ok, ch = pcall(utf8.char, code)
            if ok then
                return ch
            end
        end
        if code < 128 then
            return string.char(code)
        end
        return "?"
    end

    local function parse_string(str, pos)
        -- pos points to opening '"'
        pos = pos + 1
        local out = {}
        local len = #str
        while pos <= len do
            local ch = string.sub(str, pos, pos)
            if ch == '"' then
                return table.concat(out), pos + 1
            elseif ch == "\\" then
                local esc = string.sub(str, pos + 1, pos + 1)
                if esc == '"' or esc == "\\" or esc == "/" then
                    table.insert(out, esc)
                    pos = pos + 2
                elseif esc == "b" then
                    table.insert(out, "\b")
                    pos = pos + 2
                elseif esc == "f" then
                    table.insert(out, "\f")
                    pos = pos + 2
                elseif esc == "n" then
                    table.insert(out, "\n")
                    pos = pos + 2
                elseif esc == "r" then
                    table.insert(out, "\r")
                    pos = pos + 2
                elseif esc == "t" then
                    table.insert(out, "\t")
                    pos = pos + 2
                elseif esc == "u" then
                    local hex4 = string.sub(str, pos + 2, pos + 5)
                    if #hex4 < 4 then
                        error("invalid unicode escape in JSON string")
                    end
                    table.insert(out, decode_unicode_escape(hex4))
                    pos = pos + 6
                else
                    error("invalid JSON escape sequence: \\" .. esc)
                end
            else
                local next_special = string.find(str, '["\\]', pos)
                if not next_special then
                    error("unterminated JSON string")
                end
                if next_special > pos then
                    table.insert(out, string.sub(str, pos, next_special - 1))
                end
                pos = next_special
            end
        end
        error("unterminated JSON string")
    end

    local function parse_number(str, pos)
        local s, e = string.find(str, "^%-?%d+%.?%d*[eE]?[%+%-]?%d*", pos)
        if not s then
            error("invalid JSON number at position " .. tostring(pos))
        end
        local num = tonumber(string.sub(str, s, e))
        if num == nil then
            error("failed to parse JSON number at position " .. tostring(pos))
        end
        return num, e + 1
    end

    local function parse_array(str, pos)
        pos = skip_ws(str, pos + 1)
        local arr = {}
        if string.sub(str, pos, pos) == "]" then
            return arr, pos + 1
        end
        local idx = 1
        while true do
            local val
            val, pos = parse_value(str, pos)
            arr[idx] = val
            idx = idx + 1
            pos = skip_ws(str, pos)
            local ch = string.sub(str, pos, pos)
            if ch == "]" then
                return arr, pos + 1
            elseif ch == "," then
                pos = skip_ws(str, pos + 1)
            else
                error("expected ',' or ']' in JSON array at position " .. tostring(pos))
            end
        end
    end

    local function parse_object(str, pos)
        pos = skip_ws(str, pos + 1)
        local obj = {}
        if string.sub(str, pos, pos) == "}" then
            return obj, pos + 1
        end
        while true do
            if string.sub(str, pos, pos) ~= '"' then
                error("expected JSON string key at position " .. tostring(pos))
            end
            local key, val
            key, pos = parse_string(str, pos)
            pos = skip_ws(str, pos)
            if string.sub(str, pos, pos) ~= ":" then
                error("expected ':' after JSON object key at position " .. tostring(pos))
            end
            pos = skip_ws(str, pos + 1)
            val, pos = parse_value(str, pos)
            obj[key] = val
            pos = skip_ws(str, pos)
            local ch = string.sub(str, pos, pos)
            if ch == "}" then
                return obj, pos + 1
            elseif ch == "," then
                pos = skip_ws(str, pos + 1)
            else
                error("expected ',' or '}' in JSON object at position " .. tostring(pos))
            end
        end
    end

    parse_value = function(str, pos)
        pos = skip_ws(str, pos)
        local ch = string.sub(str, pos, pos)
        if ch == "" then
            error("unexpected end of JSON input")
        elseif ch == '"' then
            return parse_string(str, pos)
        elseif ch == "{" then
            return parse_object(str, pos)
        elseif ch == "[" then
            return parse_array(str, pos)
        elseif ch == "t" and string.sub(str, pos, pos + 3) == "true" then
            return true, pos + 4
        elseif ch == "f" and string.sub(str, pos, pos + 4) == "false" then
            return false, pos + 5
        elseif ch == "n" and string.sub(str, pos, pos + 3) == "null" then
            return nil, pos + 4
        else
            return parse_number(str, pos)
        end
    end

    json_decode = function(str)
        if type(str) ~= "string" or #str == 0 then
            return nil, "empty JSON response"
        end
        local ok, val = pcall(function()
            local parsed, _ = parse_value(str, 1)
            return parsed
        end)
        if not ok then
            return nil, tostring(val)
        end
        return val, nil
    end
end

local function telegram_post(method_name, payload, timeout_ms)
    local resp = kumo.http.request({
        method = "POST",
        url = TELEGRAM_BASE_URL .. "/" .. method_name,
        headers = {
            ["Content-Type"] = "application/json",
        },
        body = payload,
        timeout_ms = timeout_ms or 10000,
    })

    if type(resp) ~= "table" then
        error("unexpected kumo.http.request response")
    end

    local decoded, decode_err = json_decode(resp.body)
    if resp.status < 200 or resp.status >= 300 then
        local desc = (type(decoded) == "table" and decoded.description) or resp.body
        error("Telegram API HTTP " .. tostring(resp.status) .. ": " .. tostring(desc))
    end
    if decode_err then
        error("failed to decode Telegram response: " .. tostring(decode_err))
    end
    if type(decoded) == "table" and decoded.ok == false then
        error("Telegram API error: " .. tostring(decoded.description or "unknown error"))
    end

    return decoded
end

local function send_telegram_message(chat_id, text, reply_markup)
    local body = {
        chat_id = chat_id,
        text = text,
    }
    if reply_markup ~= nil then
        body.reply_markup = reply_markup
    end
    return telegram_post("sendMessage", body, 10000)
end

local function send_approval_prompt(chat_id, approval_id, summary)
    local text = "Approval Required\nID: " .. approval_id .. "\n\n" .. summary
    local reply_markup = {
        inline_keyboard = {
            {
                {
                    text = "Approve",
                    callback_data = "approve:" .. approval_id,
                },
                {
                    text = "Deny",
                    callback_data = "deny:" .. approval_id,
                },
            },
        },
    }
    return send_telegram_message(chat_id, text, reply_markup)
end

local function parse_approval_callback(data)
    if type(data) ~= "string" then
        return nil, nil
    end
    local decision, approval_id = string.match(data, "^(approve):(.+)$")
    if decision and approval_id then
        return decision, approval_id
    end
    decision, approval_id = string.match(data, "^(deny):(.+)$")
    if decision and approval_id then
        return decision, approval_id
    end
    local short_apr = string.match(data, "^apr:(.+)$")
    if short_apr then
        return "approve", short_apr
    end
    local short_deny = string.match(data, "^dny:(.+)$")
    if short_deny then
        return "deny", short_deny
    end
    return nil, nil
end

local function handle_update(update)
    local messages_emitted = 0
    local approvals_submitted = 0

    local msg = update.message
    if type(msg) == "table" and type(msg.chat) == "table" then
        local chat_id_str = tostring(msg.chat.id)
        kumo.kv.set(KV_LAST_CHAT_ID, chat_id_str)

        local text = msg.text or msg.caption
        if type(text) == "string" and #text > 0 then
            local from_id = (type(msg.from) == "table" and msg.from.id) or msg.chat.id
            local username = type(msg.from) == "table" and msg.from.username or nil
            kumo.channel.emit_message({
                channel = "telegram",
                external_user_id = tostring(from_id),
                external_chat_id = chat_id_str,
                content = text,
                metadata = {
                    update_id = update.update_id,
                    message_id = msg.message_id,
                    username = username,
                },
            })
            messages_emitted = messages_emitted + 1
        end
    end

    local cb = update.callback_query
    if type(cb) == "table" then
        local decision, approval_id = parse_approval_callback(cb.data)
        if decision and approval_id then
            local from_id = (type(cb.from) == "table" and cb.from.id) or "unknown"
            kumo.channel.submit_approval(approval_id, decision, {
                decided_by = "telegram:" .. tostring(from_id),
                reason = "Telegram inline button (" .. decision .. ")",
            })
            approvals_submitted = approvals_submitted + 1

            local ack_ok, ack_err = pcall(telegram_post, "answerCallbackQuery", {
                callback_query_id = cb.id,
                text = "Recorded: " .. decision,
            }, 5000)
            if not ack_ok then
                kumo.log.warn("answerCallbackQuery failed:", tostring(ack_err))
            end
        end
    end

    return messages_emitted, approvals_submitted
end

local function poll_telegram_updates(opts)
    local timeout_sec = 0
    local limit = 50
    if type(opts) == "table" then
        if type(opts.timeout_sec) == "number" then
            timeout_sec = math.max(0, math.min(30, math.floor(opts.timeout_sec)))
        end
        if type(opts.limit) == "number" then
            limit = math.max(1, math.min(100, math.floor(opts.limit)))
        end
    end

    local offset = tonumber(kumo.kv.get(KV_OFFSET)) or 0
    local http_timeout_ms = (timeout_sec + 5) * 1000
    local res = telegram_post("getUpdates", {
        offset = offset,
        limit = limit,
        timeout = timeout_sec,
        allowed_updates = { "message", "callback_query" },
    }, http_timeout_ms)

    local updates = (type(res) == "table" and type(res.result) == "table") and res.result or {}
    local processed = 0
    local messages_emitted = 0
    local approvals_submitted = 0
    local next_offset = offset

    for _, update in ipairs(updates) do
        if type(update) == "table" then
            processed = processed + 1
            local m_count, a_count = handle_update(update)
            messages_emitted = messages_emitted + m_count
            approvals_submitted = approvals_submitted + a_count
            if type(update.update_id) == "number" and (update.update_id + 1) > next_offset then
                next_offset = update.update_id + 1
            end
        end
    end

    if next_offset > offset then
        kumo.kv.set(KV_OFFSET, next_offset)
    end

    return {
        ok = true,
        processed = processed,
        messages_emitted = messages_emitted,
        approvals_submitted = approvals_submitted,
        offset = offset,
        next_offset = next_offset,
    }
end

kumo.tool({
    name = "telegram_poll_updates",
    description = "Poll Telegram Bot API getUpdates using persisted KV offset, emit incoming messages, and handle approval callback queries.",
    parameters = {
        type = "object",
        properties = {
            timeout_sec = {
                type = "integer",
                description = "Long-poll timeout in seconds (0-30, default 0)",
            },
            limit = {
                type = "integer",
                description = "Maximum updates per request (1-100, default 50)",
            },
        },
    },
}, function(args)
    return poll_telegram_updates(args)
end)

kumo.tool({
    name = "telegram_send_message",
    description = "Send a plain text message to a Telegram chat (defaults to last active chat stored in KV).",
    parameters = {
        type = "object",
        properties = {
            chat_id = {
                type = "string",
                description = "Target Telegram chat_id; falls back to last seen chat in KV",
            },
            text = {
                type = "string",
                description = "Message body to send",
            },
        },
        required = { "text" },
    },
}, function(args)
    local chat_id = args.chat_id or kumo.kv.get(KV_LAST_CHAT_ID)
    if not chat_id then
        error("telegram_send_message requires 'chat_id' or an existing active chat in KV")
    end
    local resp = send_telegram_message(tostring(chat_id), tostring(args.text), nil)
    return {
        ok = true,
        chat_id = tostring(chat_id),
        message_id = type(resp.result) == "table" and resp.result.message_id or nil,
    }
end)

kumo.tool({
    name = "telegram_send_approval",
    description = "Send an Approval Gate prompt with inline Approve/Deny buttons to Telegram.",
    parameters = {
        type = "object",
        properties = {
            approval_id = {
                type = "string",
                description = "Idempotent approval_id to approve or deny",
            },
            summary = {
                type = "string",
                description = "Human-readable summary of the gated action",
            },
            chat_id = {
                type = "string",
                description = "Target Telegram chat_id; falls back to last seen chat in KV",
            },
        },
        required = { "approval_id", "summary" },
    },
}, function(args)
    local chat_id = args.chat_id or kumo.kv.get(KV_LAST_CHAT_ID)
    if not chat_id then
        error("telegram_send_approval requires 'chat_id' or an existing active chat in KV")
    end
    local resp = send_approval_prompt(tostring(chat_id), tostring(args.approval_id), tostring(args.summary))
    return {
        ok = true,
        approval_id = args.approval_id,
        chat_id = tostring(chat_id),
        message_id = type(resp.result) == "table" and resp.result.message_id or nil,
    }
end)

kumo.on("on_turn_end", { priority = 10 }, function(payload)
    if type(payload) ~= "table" then
        return { action = "continue" }
    end

    local channel = payload.channel
    local chat_id = payload.external_chat_id or payload.chat_id
    if not chat_id and type(payload.metadata) == "table" then
        chat_id = payload.metadata.external_chat_id or payload.metadata.chat_id
    end

    local reply_text = payload.response_text or payload.reply or payload.content
    if not reply_text and type(payload.message) == "table" then
        reply_text = payload.message.content
    end

    if (channel == "telegram" or chat_id ~= nil) and type(reply_text) == "string" and #reply_text > 0 then
        local target_chat = chat_id or kumo.kv.get(KV_LAST_CHAT_ID)
        if target_chat ~= nil then
            local ok, err = pcall(send_telegram_message, tostring(target_chat), reply_text, nil)
            if not ok then
                kumo.log.warn("telegram on_turn_end sendMessage failed:", tostring(err))
            end
        end
    end

    return { action = "continue" }
end)

kumo.log.info("channel-telegram plugin initialized")
