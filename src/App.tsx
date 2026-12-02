import { useState } from "react";
import { loggedInvoke } from "./services/tauri-client";
import type { AppErrorResponse, HealthStatus } from "./types";

/**
 * JobPilot 데스크톱 애플리케이션의 최소 실행 스켈레톤 루트 컴포넌트.
 *
 * - 목적: 백엔드 상태 점검(`health_check`) IPC 연결 가능 여부와 초기 준비 상태를 최소 마크업으로 표시한다.
 * - 입력: 없음
 * - 반환값: 최소 상태 표시 UI를 렌더링하는 JSX 요소
 * - 에러: IPC 호출 중 오류가 발생하면 내부 상태로 오류 메시지를 포착하여 화면에 표시한다.
 */
export function App() {
  const [health, setHealth] = useState<HealthStatus | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);

  /**
   * 백엔드 `health_check` 커맨드를 호출하여 Trace ID 전파 상태를 확인한다.
   *
   * - 목적: `loggedInvoke`를 통해 Rust 컨트롤러와의 기본 IPC 왕복 및 `x-trace-id` 반환을 검증한다.
   * - 입력: 없음
   * - 반환값: 비동기 상태 갱신을 수행하는 Promise<void>
   * - 에러: 비-Tauri 브라우저 환경이거나 백엔드 호출 실패 시 오류 안내 메시지를 상태에 저장한다.
   */
  async function handleHealthCheck(): Promise<void> {
    setErrorMessage(null);

    try {
      const result = await loggedInvoke<HealthStatus>("health_check");
      setHealth(result);
    } catch (error: unknown) {
      const structured = error as Partial<AppErrorResponse> | null;
      const fallbackMessage =
        structured?.message ??
        (error instanceof Error
          ? error.message
          : "백엔드 상태 점검 호출에 실패했습니다.");
      setErrorMessage(fallbackMessage);
    }
  }

  return (
    <main>
      <h1>JobPilot</h1>
      <p>애플리케이션 실행 준비 완료</p>
      <button type="button" onClick={handleHealthCheck}>
        백엔드 상태 점검
      </button>
      {health ? (
        <p>
          상태: {health.status} (trace_id: {health.trace_id})
        </p>
      ) : null}
      {errorMessage ? <p>오류: {errorMessage}</p> : null}
    </main>
  );
}

export default App;
