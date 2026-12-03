/**
 * Vite 클라이언트 및 정적 애셋(`.png`, `.svg`, `.css` 등) 모듈 타입 선언 파일.
 * - `tsconfig.json`의 `include: ["src"]` 범위에서 정적 이미지 import 시 `TS2307` 컴파일 오류를 방지한다.
 */
/// <reference types="vite/client" />
