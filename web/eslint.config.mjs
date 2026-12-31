// Flat config for the plain-ES-module frontend. The goal is not stylistic policing: it is catching
// the class of mistakes this codebase actually hit (undefined identifiers, unused bindings,
// accidental globals) without a build step or a formatter.
export default [
  {
    files: ["static/**/*.js"],
    languageOptions: {
      ecmaVersion: 2023,
      sourceType: "module",
      globals: {
        window: "readonly", document: "readonly", navigator: "readonly", location: "readonly",
        localStorage: "readonly", sessionStorage: "readonly", fetch: "readonly", console: "readonly",
        setTimeout: "readonly", clearTimeout: "readonly", setInterval: "readonly", clearInterval: "readonly",
        requestAnimationFrame: "readonly", cancelAnimationFrame: "readonly", CustomEvent: "readonly",
        Event: "readonly", KeyboardEvent: "readonly", URL: "readonly", URLSearchParams: "readonly",
        FormData: "readonly", Blob: "readonly", File: "readonly", Image: "readonly", Audio: "readonly",
        performance: "readonly", matchMedia: "readonly", getComputedStyle: "readonly",
        IntersectionObserver: "readonly", ResizeObserver: "readonly", MutationObserver: "readonly",
        AbortController: "readonly", crypto: "readonly", HTMLElement: "readonly", Node: "readonly",
        screen: "readonly", history: "readonly", alert: "readonly", confirm: "readonly", prompt: "readonly",
        caches: "readonly", self: "readonly", ServiceWorkerGlobalScope: "readonly",
        TextDecoder: "readonly", TextEncoder: "readonly", FileReader: "readonly", CSS: "readonly",
        NodeFilter: "readonly", STPrefs: "readonly", ST: "readonly",
      },
    },
    rules: {
      "no-undef": "error",
      "no-unused-vars": ["warn", { argsIgnorePattern: "^_", varsIgnorePattern: "^_" }],
      "no-redeclare": "error",
      "no-dupe-keys": "error",
      "no-dupe-args": "error",
      "no-unreachable": "error",
      "no-constant-condition": ["error", { checkLoops: false }],
      "no-fallthrough": "error",
      "no-self-assign": "error",
      "no-shadow-restricted-names": "error",
      "no-unsafe-negation": "error",
      "no-useless-escape": "warn",
      "eqeqeq": ["warn", "smart"],
    },
  },
  { ignores: ["static/sw.js"] },
];
