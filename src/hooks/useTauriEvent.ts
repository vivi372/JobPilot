import { useEffect, useRef } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { TauriEventHandler } from "../types";

/**
 * Tauri 백엔드 푸시 이벤트를 구독하고 컴포넌트 언마운트 시 안전하게 정리하는 커스텀 훅.
 *
 * - 목적: `@tauri-apps/api/event`의 `listen` 생명주기를 React 훅으로 캡슐화하여, 렌더링마다 리스너를 재등록하지 않고 최신 핸들러를 호출한다.
 * - 입력:
 *   - `eventName`: 구독할 Tauri 백엔드 이벤트 이름 (예: `"job-status-changed"`)
 *   - `handler`: 이벤트 페이로드(`T`)를 수신할 콜백 핸들러
 * - 반환값: 없음 (`void`)
 * - 에러: 비-Tauri 브라우저/테스트 환경 등에서 `listen`이 실패하더라도 미처리 프로미스 거부(unhandled rejection)를 발생시키지 않고 `console.warn`으로 경고를 기록한다.
 */
export function useTauriEvent<T>(
  eventName: string,
  handler: TauriEventHandler<T>,
): void {
  const handlerRef = useRef<TauriEventHandler<T>>(handler);

  useEffect(() => {
    handlerRef.current = handler;
  }, [handler]);

  useEffect(() => {
    let isCleanedUp = false;
    let unlisten: UnlistenFn | undefined;

    listen<T>(eventName, (event) => {
      if (isCleanedUp) {
        return;
      }
      handlerRef.current(event.payload);
    })
      .then((unlistenFn) => {
        if (isCleanedUp) {
          unlistenFn();
          return;
        }
        unlisten = unlistenFn;
      })
      .catch((error: unknown) => {
        console.warn(
          `[useTauriEvent] "${eventName}" 이벤트 리스너 등록에 실패했습니다:`,
          error,
        );
      });

    return () => {
      isCleanedUp = true;
      if (unlisten) {
        unlisten();
        unlisten = undefined;
      }
    };
  }, [eventName]);
}
