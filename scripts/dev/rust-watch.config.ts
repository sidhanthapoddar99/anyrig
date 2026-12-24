// Source paths and commands belong together. Commands run in order, from the repo root.
// Keep generated files and target directories out of paths.
// ctl dev sets API_PORT from .env; an empty one stops the watcher with its own message.
export default {
  paths: ['shared', 'data', 'providers', 'engine', 'interface', 'Cargo.toml', 'Cargo.lock', 'VERSION']
    .map(path => `apps/anyrig/${path}`),
  commands: [['cargo', 'run', '--manifest-path', 'apps/anyrig/Cargo.toml', '-p', 'anyrig', '--',
    'serve', '--port', process.env.API_PORT ?? '',
    '--page', `http://127.0.0.1:${process.env.WEB_APP_PORT ?? ''}`]],
  debounceMs: 500,
};
