import { defineConfig } from "vite"
export default defineConfig({
    build: { rolldownOptions: { input: ["index.html", "download/index.html"] } },
})
