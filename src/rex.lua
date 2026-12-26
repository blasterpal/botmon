-- Return only local tab labels and root status metadata. Never request terminal text.
local host = rex.call("server.status").host_id
local result = {}
local function items(t) return type(t) == "table" and t or {} end
local function inspect(session, window, block)
  if not host or block.host_id ~= host or block.creator_name ~= "com.superlogical.terminal" then return end
  local function query(method)
    return rex.call("block.method", {
      session_id = session.session_id, block_id = block.block_id, method = method
    })
  end
  -- Only use the foreground PID. Never inspect argv0, paths, or terminal text.
  local processes = query("process")
  local fg = processes and processes.foreground
  if type(fg) ~= "table" or not fg.pid then return end
  local label = window.label
  if not label or label == "" then label = session.label end
  local report = {pid = fg.pid, label = string.sub(label, 1, 80)}
  local status = query("program_status")
  local root = status and type(status.records) == "table" and status.records[1]
  if root and not root.id and type(root.owner) == "table" and root.owner.pid == fg.pid then
    report.name = root.owner.name
    report.state = root.state
    report.updated = root.updated_at
  end
  table.insert(result, report)
end
for _, session in ipairs(items(rex.call("session.list").sessions)) do
  local attached = rex.call("session.attach", {session_id = session.session_id})
  if attached and attached.view and type(attached.view.windows) == "table" then
    for _, window in ipairs(attached.view.windows) do
      for _, layer in ipairs(items(window.layers)) do
        for _, block in ipairs(items(layer.blocks)) do
          if #result >= 512 then return result end
          inspect(session, window, block)
        end
      end
    end
  end
end
return result
