import { defineConfig } from "vitest/config";

// The tests cover the modules of the interface, not the components: no browser is needed.
export default defineConfig({ test: { include: ["tests/**/*.test.ts"], environment: "node" } });
