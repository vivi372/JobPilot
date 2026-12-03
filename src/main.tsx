import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
// Tailwind CSS v4 및 JobPilot 브랜드 전역 스타일시트 로드
import "./index.css";
import App from "./App";

// 루트 DOM 컨테이너를 조회하여 React 애플리케이션을 마운트한다.
const rootElement = document.getElementById("root");

if (!rootElement) {
  throw new Error("루트 마운트 대상(#root) 요소를 찾을 수 없습니다.");
}

createRoot(rootElement).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
