import "@testing-library/jest-dom/vitest";

import { createTestingPinia } from "@pinia/testing";
import { cleanup } from "@testing-library/vue";
import { config } from "@vue/test-utils";
import { afterEach, beforeEach, vi } from "vitest";

const mockWindow = {
  close: vi.fn(),
  minimize: vi.fn(),
  maximize: vi.fn(),
  toggleMaximize: vi.fn(),
  hide: vi.fn(),
  show: vi.fn(),
};

const mockWebview = {
  setZoom: vi.fn().mockResolvedValue(undefined),
};

// Global Tauri API mocks for Vitest
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn().mockResolvedValue({}),
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => mockWindow,
}));

vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => mockWebview,
}));

vi.mock("@tauri-apps/plugin-global-shortcut", () => ({
  register: vi.fn().mockResolvedValue(undefined),
  unregister: vi.fn().mockResolvedValue(undefined),
  unregisterAll: vi.fn().mockResolvedValue(undefined),
  isRegistered: vi.fn().mockResolvedValue(false),
}));

vi.mock("@tauri-apps/plugin-log", () => ({
  attachConsole: vi.fn().mockResolvedValue(vi.fn()),
  attachLogger: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
  warn: vi.fn(),
  debug: vi.fn(),
  trace: vi.fn(),
}));

// Global Testing Pinia plugin for Vue Testing Library / Vue Test Utils
beforeEach(() => {
  config.global.plugins = [createTestingPinia({ stubActions: false })];
});

// Automatically cleanup DOM after each test
afterEach(() => {
  cleanup();
});
