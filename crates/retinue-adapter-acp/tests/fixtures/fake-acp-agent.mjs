import fs from "node:fs";
import readline from "node:readline";
import { spawn } from "node:child_process";

const mode = process.argv[2] ?? "success";
const INTERLEAVE_DELAY_MS = 5000;
const pidArgument = process.argv[3];
// The Antigravity fixture uses argv[3] as its profile folder, never a log.
const antigravityRoot = mode === "antigravity-children" ? pidArgument : undefined;
const pidLog = antigravityRoot ? undefined : pidArgument?.includes("/") || pidArgument?.includes("\\") ? pidArgument : undefined;
// 11 December 2026: a grandchild that inherits stdout, as `opencode serve`
// does under `opencode acp`. The session close must end it too.
const grandchildFile = process.argv[5];
if (grandchildFile) {
  const grandchild = spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)"], { stdio: ["ignore", "inherit", "ignore"] });
  fs.writeFileSync(grandchildFile, String(grandchild.pid));
}
const crashEnabled = (mode === "crash" || mode === "crash-reject") && (!pidLog || !fs.existsSync(pidLog) || !fs.readFileSync(pidLog, "utf8").includes("start:"));
const input = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
const sessions = new Set();
const prompts = new Map();
const permissions = new Map();
let nextSession = 1;
let initializeRequest = null;

function record(value) {
  if (pidLog) fs.appendFileSync(pidLog, `${value}\n`);
}

record(`start:${process.pid}`);
process.on("exit", () => record(`exit:${process.pid}`));

function send(message) {
  process.stdout.write(JSON.stringify(message) + "\n");
}

// Writes the records `agy` 1.5 leaves for a sub-agent that outlives its launch
// call: the child's own session folder, its inbox holding the parent's launch
// message, its transcript, and later the report into the parent's inbox.
function antigravityChildren(sessionId, launchCallId) {
  const reportDelayMs = Number(process.argv[4] ?? 700);
  const root = antigravityRoot;
  if (!root) return;
  const child = "child-0001";
  const write = (relative, body) => {
    const file = `${root}/${relative}`;
    fs.mkdirSync(file.slice(0, file.lastIndexOf("/")), { recursive: true });
    fs.writeFileSync(file, body);
  };
  write(`brain/${sessionId}/.system_generated/subagents/${child}.json`, JSON.stringify({ conversationId: child, state: "SUBAGENT_STATE_ALIVE", subagentDescriptor: { typeName: "research", role: "researcher" }, spawnStepIndex: 1 }));
  write(`brain/${child}/.system_generated/messages/launch.json`, JSON.stringify({ id: "launch", sender: sessionId, recipient: child, priority: "MESSAGE_PRIORITY_HIGH", sourceMetadata: { tool: { conversationId: sessionId, toolCall: { id: launchCallId, name: "invoke_subagent", argumentsJson: JSON.stringify({ Role: "researcher", Prompt: "Audit the tests" }) } } } }));
  const transcript = [
    { step_index: 0, type: "SYSTEM_MESSAGE", status: "DONE", content: "Audit the tests" },
    { step_index: 1, type: "PLANNER_RESPONSE", status: "DONE", content: "Checking the tests", tool_calls: [{ name: "run_command", args: { CommandLine: "\"npm test\"", Cwd: "\"C:\\\\work\"" } }] },
    { step_index: 2, type: "GENERIC", status: "DONE", content: "Created At: now\nCompleted At: now\n24 tests passed" },
  ].map((step) => JSON.stringify(step)).join("\n");
  write(`brain/${child}/.system_generated/logs/transcript.jsonl`, `${transcript}\n`);
  fs.mkdirSync(`${root}/brain/${sessionId}/.system_generated/messages`, { recursive: true });
  setTimeout(() => {
    write(`brain/${sessionId}/.system_generated/messages/report.json`, JSON.stringify({ id: "report", sender: child, recipient: sessionId, priority: "MESSAGE_PRIORITY_HIGH", content: "the tests pass" }));
    // The runtime dequeues the wake into the parent's transcript and the parent
    // answers it with no prompt open: that reply belongs to the same turn.
    write(`brain/${sessionId}/.system_generated/logs/transcript.jsonl`, `${JSON.stringify({ step_index: 2, type: "SYSTEM_MESSAGE", status: "DONE", content: "priority=MESSAGE_PRIORITY_HIGH the tests pass" })}\n`);
    setTimeout(() => {
      write(`brain/${sessionId}/.system_generated/messages/read.json`, JSON.stringify({ report: true }));
      write(`brain/${sessionId}/.system_generated/logs/transcript.jsonl`, [
        { step_index: 2, type: "SYSTEM_MESSAGE", status: "DONE", content: "priority=MESSAGE_PRIORITY_HIGH the tests pass" },
        { step_index: 3, type: "PLANNER_RESPONSE", status: "DONE", content: "Every test passes." },
      ].map((step) => JSON.stringify(step)).join("\n") + "\n");
      send({ jsonrpc: "2.0", method: "session/update", params: { sessionId, update: { sessionUpdate: "agent_message_chunk", content: { type: "text", text: "Every test passes." } } } });
    }, 200);
  }, reportDelayMs);
}

function finishPrompt(sessionId, stopReason) {
  const prompt = prompts.get(sessionId);
  if (!prompt) return;
  send({ jsonrpc: "2.0", id: prompt.id, result: { stopReason } });
  prompts.delete(sessionId);
}

function configOptions() {
  // Like Antigravity's `agy acp`: no `retinue` mode, and effort is its own
  // `thought_level` option (22 November 2026).
  if (mode === "no-agent-mode") {
    return [
      { id: "model", category: "model", currentValue: "model-default", options: [{ value: "model-default", name: "Default" }, { value: "model-a", name: "Model A" }] },
      { id: "thought_level", category: "thought_level", currentValue: "high", options: [{ value: "low", name: "Low" }, { value: "high", name: "High" }] },
      { id: "mode", category: "mode", currentValue: "default", options: [{ value: "default", name: "Default" }, { value: "plan", name: "Plan" }] },
    ];
  }
  return [
    { id: "model", currentValue: "model-default", options: [
      { value: "model-default", name: "Default" },
      { value: "model-a", name: "Model A" },
      { value: "model-b", name: "Model B" },
    ] },
    { id: "mode", currentValue: "build", options: [
      { value: "build", name: "Build" },
      { value: "retinue", name: "Retinue" },
    ] },
  ];
}

input.on("line", (line) => {
  let message;
  try { message = JSON.parse(line); } catch { return; }

  if (message.method === "initialize") {
    initializeRequest = message;
    send({ jsonrpc: "2.0", id: message.id, method: "client/unimplemented", params: {} });
    return;
  }
  if (message.method === "session/new") {
    const sessionId = `native-session-${nextSession++}`;
    sessions.add(sessionId);
    send({ jsonrpc: "2.0", id: message.id, result: { sessionId, configOptions: configOptions() } });
    return;
  }
  if (message.method === "session/load") {
    record(`load:${message.params.sessionId}`);
    if (mode === "crash-reject" && !crashEnabled) {
      send({ jsonrpc: "2.0", id: message.id, error: { code: -32000, message: "session not found" } });
      return;
    }
    sessions.add(message.params.sessionId);
    send({ jsonrpc: "2.0", id: message.id, result: { sessionId: message.params.sessionId, configOptions: configOptions() } });
    return;
  }
  if (message.method === "session/close") {
    sessions.delete(message.params.sessionId);
    send({ jsonrpc: "2.0", id: message.id, result: {} });
    return;
  }
  if (message.method === "session/prompt") {
    const sessionId = message.params.sessionId;
    if (crashEnabled && message.params.prompt?.[0]?.text === "crash") {
      setTimeout(() => process.exit(23), 100);
      return;
    }
    prompts.set(sessionId, message);
    send({
      jsonrpc: "2.0",
      method: "session/update",
      params: {
        sessionId,
        update: {
          sessionUpdate: "agent_message_chunk",
          content: { type: "text", text: mode === "no-agent-mode" ? `fixture prompt:${message.params.prompt?.[0]?.text}` : `fixture response:${sessionId}` },
        },
      },
    });
    if (mode === "permission") {
      const permissionId = `permission:${sessionId}`;
      permissions.set(permissionId, sessionId);
      send({
        jsonrpc: "2.0",
        id: permissionId,
        method: "session/request_permission",
        params: {
          sessionId,
          toolCall: { title: "Run fixture command", rawInput: "echo safe" },
          options: [
            { optionId: "allow_once", kind: "allow_once" },
            { optionId: "reject_once", kind: "reject_once" },
          ],
        },
      });
    } else if (mode === "cancel") {
      return;
    } else if (mode === "cancel-timeout" && sessionId.endsWith("-1")) {
      return;
    } else if (mode === "cancel-timeout" && sessionId.endsWith("-2")) {
      setTimeout(() => finishPrompt(sessionId, "end_turn"), 2500);
    } else if (mode === "exit-after-complete") {
      send({
        jsonrpc: "2.0",
        method: "session/update",
        params: { sessionId, update: { sessionUpdate: "agent_turn_complete" } },
      });
      finishPrompt(sessionId, "end_turn");
      setTimeout(() => process.exit(0), 200);
    } else if (crashEnabled) {
      return;
    } else if (mode === "interleave" && sessionId.endsWith("-1")) {
      setTimeout(() => finishPrompt(sessionId, "end_turn"), INTERLEAVE_DELAY_MS);
    } else if (mode === "antigravity-children") {
      send({
        jsonrpc: "2.0",
        method: "session/update",
        params: {
          sessionId,
          update: {
            sessionUpdate: "tool_call",
            toolCallId: "call-launch",
            tool: "invoke_subagent",
            kind: "other",
            title: "Run invoke_subagent",
            status: "completed",
            rawInput: { Role: "researcher", Prompt: "Audit the tests" },
          },
        },
      });
      antigravityChildren(sessionId, "call-launch");
      // The launch call outlives the prompt: `agy` has already answered while
      // the child is still working.
      finishPrompt(sessionId, "end_turn");
    } else {
      finishPrompt(sessionId, "end_turn");
    }
    return;
  }
  if (message.method === "session/cancel") {
    if (mode === "cancel-timeout" && message.params.sessionId.endsWith("-1")) return;
    finishPrompt(message.params.sessionId, "cancelled");
    return;
  }
  if (message.method === "session/set_config_option") {
    const options = configOptions();
    const option = options.find((entry) => entry.id === message.params.configId);
    if (option) option.currentValue = message.params.value;
    send({ jsonrpc: "2.0", id: message.id, result: { configOptions: options } });
    return;
  }
  if (message.method === "initialized") {
    return;
  }
  const sessionId = permissions.get(message.id);
  if (sessionId && message.result?.outcome) {
    finishPrompt(sessionId, message.result.outcome.outcome === "cancelled" ? "cancelled" : "end_turn");
  }
  if (message.id === initializeRequest?.id && message.error?.code === -32601) {
    send({ jsonrpc: "2.0", id: initializeRequest.id, result: { protocolVersion: 1, agentCapabilities: { loadSession: true } } });
  }
});
