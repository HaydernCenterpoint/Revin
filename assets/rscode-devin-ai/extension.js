'use strict';

const vscode = require('vscode');
const http = require('http');

const port = parseInt(process.env.DEVIN_RUST_BRIDGE_PORT || '0', 10);
const token = process.env.DEVIN_RUST_BRIDGE_TOKEN || '';

function postJson(path, payload) {
  if (!port || !token) return;
  const body = Buffer.from(JSON.stringify(payload), 'utf8');
  const req = http.request(
    {
      hostname: '127.0.0.1',
      port,
      path,
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'Content-Length': body.length,
        'X-Devin-Token': token,
      },
      timeout: 1500,
    },
    (res) => {
      res.resume();
    }
  );
  req.on('error', () => {});
  req.on('timeout', () => req.destroy());
  req.write(body);
  req.end();
}

function getJson(path, cb) {
  if (!port || !token) return;
  const req = http.request(
    {
      hostname: '127.0.0.1',
      port,
      path,
      method: 'GET',
      headers: { 'X-Devin-Token': token },
      timeout: 1500,
    },
    (res) => {
      let data = '';
      res.setEncoding('utf8');
      res.on('data', (chunk) => {
        if (data.length < 131072) data += chunk;
      });
      res.on('end', () => {
        try {
          cb(JSON.parse(data));
        } catch (_) {}
      });
    }
  );
  req.on('error', () => {});
  req.on('timeout', () => req.destroy());
  req.end();
}

function collectContext() {
  const editor = vscode.window.activeTextEditor;
  if (!editor) {
    return {
      file: '',
      relativePath: '',
      language: '',
      startLine: 0,
      endLine: 0,
      selection: '',
      diagnosticsCount: 0,
      diagnosticsSummary: '',
    };
  }
  const doc = editor.document;
  const sel = editor.selection;
  const startLine = sel.start.line + 1;
  const endLine = sel.end.line + 1;
  let selected = '';
  if (!sel.isEmpty) {
    selected = doc.getText(sel).slice(0, 12000);
  }
  const diags = vscode.languages
    .getDiagnostics(doc.uri)
    .filter((d) => d.severity === vscode.DiagnosticSeverity.Error || d.severity === vscode.DiagnosticSeverity.Warning);
  const summary = diags
    .slice(0, 10)
    .map((d) => 'Line ' + (d.range.start.line + 1) + ': ' + d.message)
    .join('\n');
  return {
    file: doc.uri.fsPath || '',
    relativePath: vscode.workspace.asRelativePath(doc.uri, false) || '',
    language: doc.languageId || '',
    startLine,
    endLine,
    selection: selected,
    diagnosticsCount: diags.length,
    diagnosticsSummary: summary,
  };
}

async function handleCommand(cmd) {
  if (!cmd || !cmd.kind) return;
  try {
    if (cmd.kind === 'openFile' && cmd.path) {
      const uri = vscode.Uri.file(cmd.path);
      const doc = await vscode.workspace.openTextDocument(uri);
      const editor = await vscode.window.showTextDocument(doc, { preview: false });
      if (cmd.line && cmd.line > 0) {
        const pos = new vscode.Position(Math.max(0, cmd.line - 1), 0);
        editor.selection = new vscode.Selection(pos, pos);
        editor.revealRange(new vscode.Range(pos, pos), vscode.TextEditorRevealType.InCenter);
      }
    } else if (cmd.kind === 'openFolder' && cmd.path) {
      const uri = vscode.Uri.file(cmd.path);
      await vscode.commands.executeCommand('vscode.openFolder', uri, false);
    } else if (cmd.kind === 'runCommand' && cmd.command) {
      await vscode.commands.executeCommand(cmd.command);
    }
  } catch (_) {}
}

function activate(context) {
  let timer = null;
  const pushContext = () => {
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => postJson('/context', collectContext()), 80);
  };

  const sendAction = (action) => {
    postJson('/action', { action, context: collectContext() });
  };

  const status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 1000);
  status.text = '$(sparkle) Devin AI';
  status.tooltip = 'Toggle Devin AI Sidebar (Ctrl+Alt+D)';
  status.command = 'devinAi.togglePanel';
  status.show();
  context.subscriptions.push(status);

  context.subscriptions.push(
    vscode.commands.registerCommand('devinAi.askSelection', () => sendAction('ask')),
    vscode.commands.registerCommand('devinAi.explainSelection', () => sendAction('explain')),
    vscode.commands.registerCommand('devinAi.fixSelection', () => sendAction('fix')),
    vscode.commands.registerCommand('devinAi.reviewFile', () => sendAction('review')),
    vscode.commands.registerCommand('devinAi.addContext', () => sendAction('attach')),
    vscode.commands.registerCommand('devinAi.togglePanel', () => sendAction('toggle_ai')),
    vscode.commands.registerCommand('devinAi.switchToAgents', () => sendAction('switch_agents')),
    vscode.window.onDidChangeActiveTextEditor(pushContext),
    vscode.window.onDidChangeTextEditorSelection(pushContext),
    vscode.languages.onDidChangeDiagnostics(pushContext)
  );

  pushContext();

  if (port && token) {
    const interval = setInterval(() => {
      getJson('/poll', (data) => {
        if (data && Array.isArray(data.commands)) {
          for (const cmd of data.commands) {
            handleCommand(cmd);
          }
        }
      });
    }, 250);
    context.subscriptions.push({ dispose: () => clearInterval(interval) });
  }
}

function deactivate() {}

module.exports = { activate, deactivate };
