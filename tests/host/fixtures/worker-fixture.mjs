#!/usr/bin/env node
/**
 * M1-05 host 集成测试桩（test double）—— **不是原版 worker 验收**。
 *
 * 仅用于控制面 / 队列 / 清理 / 慢消费者 / 故障 / 代次隔离等 host 行为测试。
 * 线上协议形状对齐 `studio-protocol` 的 worker 信封：
 * - stdin:  `{seq, command, payload}`
 * - stdout: `{seq, ts, event, payload}`（NDJSON）
 * - stderr: 诊断日志（host 持续排空，不进入协议流）
 *
 * 模式（`--mode <name>`）：
 * - `normal`（默认）：ready/state/motion_done/capture_done；stop/shutdown 退出。
 * - `crash`：open 后发致命 `worker_failed` 事件并退出。
 * - `webgl`：发致命 `webgl_context_lost` 事件并退出。
 * - `delayed`：就绪前等待一段时间（用于加载期 status / stale 测试）。
 */

import { createHash } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import readline from 'node:readline';

const args = {};
for (let i = 2; i < process.argv.length; i += 1) {
  if (process.argv[i] && process.argv[i].startsWith('--')) {
    args[process.argv[i].slice(2)] = process.argv[i + 1];
    i += 1;
  }
}

const sessionId = args['session-id'] || 'fixture-session';
const generation = Number(args.generation || 1);
const runDir = args['run-dir'] || '.';
const mode = args.mode || 'normal';

mkdirSync(runDir, { recursive: true });

process.stderr.write(`[fixture] mode=${mode} session=${sessionId} gen=${generation}\n`);

const iso = () => new Date().toISOString();

let eventSeq = 0;
function emit(event, payload, commandSeq = null) {
  eventSeq += 1;
  const body = commandSeq == null ? payload : { ...payload, command_seq: commandSeq };
  const line = JSON.stringify({ seq: eventSeq, ts: iso(), event, payload: body });
  process.stdout.write(`${line}\n`);
}

let lastSeq = 0;

function snapshot(phase) {
  return {
    session_id: sessionId,
    generation,
    worker: {
      pid: process.pid,
      browser_id: 'br-fixture',
      page_id: 'pg-fixture',
      webgl_context_id: 'gl-fixture',
      cloth_process_ids: [],
      load_count: 1,
      active_cloth_connections: 0,
    },
    project: null,
    phase,
    collected_at: iso(),
    latest_valid_frame_at: null,
    ready_at: null,
    action: null,
    position: null,
    cloth: null,
    stale: false,
    stale_reason: null,
  };
}

function sendReady() {
  emit('ready', {
    pid: process.pid,
    browser_id: 'br-fixture',
    page_id: 'pg-fixture',
    webgl_context_id: 'gl-fixture',
    load_count: 1,
    phase: 'running',
  });
  emit('state', { snapshot: snapshot('running') });
}

function handleCommand(envelope) {
  lastSeq = envelope.seq || lastSeq + 1;
  const cmd = envelope.command;
  const payload = envelope.payload || {};

  if (mode === 'crash' && cmd === 'open' && generation === 1) {
    sendReady();
    emit('fault', {
      code: 'worker_failed',
      message: 'fixture: simulated worker crash',
      diagnostic_path: null,
      fatal: true,
    });
    setTimeout(() => process.exit(1), 20);
    return;
  }

  if (mode === 'capture_fault' && cmd === 'capture') {
    emit('fault', {
      code: 'worker_failed',
      message: 'fixture: simulated capture failure',
      diagnostic_path: null,
      fatal: true,
    });
    return;
  }

  if (mode === 'webgl' && cmd === 'open') {
    sendReady();
    emit('fault', {
      code: 'webgl_context_lost',
      message: 'fixture: simulated WebGL context loss',
      diagnostic_path: null,
      fatal: true,
    });
    setTimeout(() => process.exit(1), 20);
    return;
  }

  switch (cmd) {
    case 'open':
      if (mode === 'delayed') {
        setTimeout(sendReady, 1200);
      } else {
        sendReady();
      }
      break;
    case 'motion':
      emit('motion_done', {
        status: 'succeeded',
        ticks: 12,
        contact_steps: 3,
        all_finite: true,
        finished_at: iso(),
      }, lastSeq);
      break;
    case 'capture': {
      const width = payload.width || 320;
      const height = payload.height || 240;
      const pngPath = join(runDir, 'capture.png');
      const pngBytes = Buffer.from(`fixture-png-${sessionId}-${generation}`);
      writeFileSync(pngPath, pngBytes);
      const fileSha256 = createHash('sha256').update(pngBytes).digest('hex');
      const metadata = {
        session_id: sessionId,
        generation,
        action_frame: null,
        camera: { view: payload.view || 'front' },
        width,
        height,
        format: 'png',
        render_backend: 'webgl',
        physics_sample_time: iso(),
        project_version: null,
        target_object_ids: payload.target_object_ids || [],
        file_sha256: fileSha256,
        bytes: pngBytes.length,
      };
      const metadataPath = join(runDir, 'capture.json');
      writeFileSync(metadataPath, JSON.stringify(metadata, null, 2));
      emit('capture_done', { png_path: pngPath, metadata }, lastSeq);
      break;
    }
    case 'stop':
    case 'shutdown':
      process.exit(0);
      break;
    default:
      break;
  }
}

const rl = readline.createInterface({ input: process.stdin });
rl.on('line', (line) => {
  const trimmed = line.trim();
  if (!trimmed) return;
  try {
    handleCommand(JSON.parse(trimmed));
  } catch (err) {
    process.stderr.write(`[fixture] bad command: ${err.message}\n`);
  }
});
rl.on('close', () => process.exit(0));
