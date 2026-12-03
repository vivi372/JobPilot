import { fileURLToPath, URL } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// Tauri v2 데스크톱 앱과 연동하기 위한 Vite 개발 서버, Tailwind CSS v4 및 경로 별칭 설정
export default defineConfig({
  plugins: [react(), tailwindcss()],
  // Tauri CLI 로그가 가려지지 않도록 콘솔 화면 지우기를 비활성화한다.
  clearScreen: false,
  server: {
    // Tauri 설정(devUrl)과 일치하도록 고정 포트를 사용한다.
    port: 1420,
    strictPort: true,
    watch: {
      // Rust 백엔드 디렉터리 변경 시 프론트엔드 불필요한 재빌드를 방지한다.
      ignored: ["**/src-tauri/**"],
    },
  },
  resolve: {
    alias: {
      // TypeScript 경로 별칭(`@/`)과 동일한 루트 기준 경로를 매핑한다.
      "@": fileURLToPath(new URL("./src", import.meta.url)),
    },
  },
});
