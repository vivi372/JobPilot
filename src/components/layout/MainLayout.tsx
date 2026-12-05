import type { ReactNode } from "react";
import { AlertTriangle, RotateCcw, X } from "lucide-react";

/**
 * 패스(`PASS`) 처리 직후 하단에 표시하는 Undo 토스트 정보 인터페이스.
 */
export interface UndoToastData {
  /** 숨김 처리된 공고의 기업명 */
  companyName: string;
  /** 패스 상태를 이전 상태로 되돌리는 콜백 */
  onUndo: () => void;
  /** 토스트를 즉시 닫는 콜백 */
  onDismiss: () => void;
}

/**
 * 비동기 IPC 또는 입력 검증 실패 시 표시하는 오류 토스트 정보 인터페이스.
 */
export interface ErrorToastData {
  /** 사용자에게 노출할 오류 안내 메시지 */
  message: string;
  /** 오류 토스트를 닫는 콜백 */
  onDismiss: () => void;
}

/**
 * 애플리케이션 전역 레이아웃(`MainLayout`) 컴포넌트 속성 인터페이스.
 */
export interface MainLayoutProps {
  /** Gemini API Key 설정 완료 여부 */
  hasGeminiKey: boolean;
  /** 현재 브라우저로 열어 지원 검토 중인 활성 공고 ID (없으면 null) */
  activeJobId: number | null;
  /** 상단 스티키 헤더 슬롯 */
  header: ReactNode;
  /** 중앙 공고 피드 등 본문 콘텐츠 슬롯 */
  children: ReactNode;
  /** 우측 설정 슬라이드 드로어 슬롯 */
  drawer?: ReactNode;
  /** 소셜 로그인 인앱 오버레이 모달 슬롯 */
  socialAuthModal?: ReactNode;
  /** 좌우 분할 스플릿 뷰어 활성 시 전체 너비 사용 여부 */
  fullBleed?: boolean;
  /** 설정 드로어·모달·스플릿 활성 시 외부 메인 화면 스크롤 잠금 여부 */
  lockScroll?: boolean;
  /** 하단 패스 되돌리기 토스트 데이터 */
  undoToast?: UndoToastData | null;
  /** 오류 알림 토스트 데이터 */
  errorToast?: ErrorToastData | null;
}

/**
 * JobPilot 데스크톱 애플리케이션의 Deep Aero Navy 루트 레이아웃 프레임 컴포넌트.
 * - 상단 상태 스트립(Gemini AI 연결 상태, 브라우저 확장 활성 지원 세션 상태), 헤더, 메인 피드, 오류/되돌리기 토스트, 드로어 슬롯을 조립한다.
 */
export function MainLayout({
  hasGeminiKey,
  activeJobId,
  header,
  children,
  drawer,
  socialAuthModal,
  fullBleed = false,
  lockScroll = false,
  undoToast = null,
  errorToast = null,
}: MainLayoutProps) {
  return (
    <div
      className={`jp-root bg-[#060B14] text-slate-200 flex flex-col selection:bg-[#00D2FF]/25 selection:text-[#7CEBFF] ${
        fullBleed || lockScroll ? "h-screen overflow-hidden" : "min-h-screen"
      }`}
    >
      {/* Tauri 데스크톱 앱 상단 상태 스트립 */}
      <div className="h-8 bg-[#040810] border-b border-[#142238] px-4 flex items-center justify-between text-[11px] text-slate-400 select-none">
        <div className="flex items-center gap-2">
          <div className="flex items-center gap-1.5 mr-2" aria-hidden="true">
            <span className="w-2.5 h-2.5 rounded-full bg-[#FF5E4D]/85 inline-block" />
            <span className="w-2.5 h-2.5 rounded-full bg-[#FFB326]/85 inline-block" />
            <span className="w-2.5 h-2.5 rounded-full bg-[#19D48F]/85 inline-block" />
          </div>
          <span className="jp-brand font-bold text-slate-200">JobPilot</span>
          <span className="jp-mono text-[10px] text-[#5D7A9E]">
            v3.1.0-tauri
          </span>
        </div>

        <div className="flex items-center gap-3">
          {/* Gemini API Key 설정 여부에 따른 연결 상태 배지 */}
          <div className="hidden sm:flex items-center gap-1.5 text-[#8BA6C9]">
            <span
              className={`w-1.5 h-1.5 rounded-full ${
                hasGeminiKey ? "bg-[#00D2FF]" : "bg-[#FF9119]"
              }`}
              aria-hidden="true"
            />
            <span>Gemini AI {hasGeminiKey ? "연결됨" : "키 미설정"}</span>
          </div>

          {/* 현재 활성화된 지원 세션(`activeJobId`) 유무에 따른 확장 연동 상태 배지 */}
          {activeJobId !== null ? (
            <div className="flex items-center gap-1.5 text-[#4CE4FF] bg-[#00D2FF]/10 px-2.5 py-0.5 rounded-full border border-[#00D2FF]/25">
              <span
                className="w-1.5 h-1.5 rounded-full bg-[#00D2FF] animate-pulse"
                aria-hidden="true"
              />
              <span>지원 세션 활성 (#{activeJobId})</span>
            </div>
          ) : (
            <div className="flex items-center gap-1.5 text-[#8BA6C9] bg-[#0D182A] px-2.5 py-0.5 rounded-full border border-[#1B2F4F]">
              <span
                className="w-1.5 h-1.5 rounded-full bg-slate-500"
                aria-hidden="true"
              />
              <span>브라우저 확장 대기</span>
            </div>
          )}
        </div>
      </div>

      {/* 상단 스티키 제어 헤더 */}
      {header}

      {/* 중앙 공고 목록 피드 메인 영역 */}
      <main
        className={
          fullBleed
            ? "flex-1 w-full px-4 py-3 overflow-hidden flex flex-col"
            : "flex-1 max-w-[1440px] w-full mx-auto px-5 sm:px-8 lg:px-10 py-6"
        }
      >
        {children}
      </main>

      {/* IPC 오류 등 비동기 작업 실패 시 표시되는 상단 우측 경고 토스트 */}
      {errorToast && (
        <div
          role="alert"
          aria-live="assertive"
          className="fixed top-12 right-4 z-50 max-w-md flex items-start gap-2.5 px-4 py-3 rounded-2xl bg-[#1F0F18]/95 border border-rose-500/45 text-rose-200 shadow-2xl shadow-black/70 backdrop-blur-md"
        >
          <AlertTriangle
            className="w-4 h-4 text-rose-400 shrink-0 mt-0.5"
            aria-hidden="true"
          />
          <p className="text-xs leading-relaxed flex-1">{errorToast.message}</p>
          <button
            type="button"
            onClick={errorToast.onDismiss}
            aria-label="오류 알림 닫기"
            className="p-1 rounded-lg text-rose-300/80 hover:text-white hover:bg-rose-500/20 transition-colors shrink-0"
          >
            <X className="w-3.5 h-3.5" aria-hidden="true" />
          </button>
        </div>
      )}

      {/* 공고 패스(PASS) 처리 시 하단에 노출되는 되돌리기 토스트 */}
      {undoToast && (
        <div
          role="status"
          aria-live="polite"
          className="fixed bottom-6 left-1/2 -translate-x-1/2 z-50 flex items-center gap-3 px-4 py-3 rounded-2xl bg-[#0E1A2E]/95 border border-[#243D66] shadow-2xl shadow-black/70 backdrop-blur-md"
        >
          <div className="text-xs text-slate-200">
            <span className="font-bold text-white">{undoToast.companyName}</span>{" "}
            공고를 목록에서 숨겼습니다.
          </div>
          <button
            type="button"
            onClick={undoToast.onUndo}
            className="inline-flex items-center gap-1 px-3 py-1 rounded-lg bg-[#00D2FF]/18 hover:bg-[#00D2FF]/28 text-[#5CE4FF] text-xs font-bold border border-[#00D2FF]/40 transition-colors shrink-0"
          >
            <RotateCcw className="w-3.5 h-3.5" aria-hidden="true" />
            <span>되돌리기</span>
          </button>
          <button
            type="button"
            onClick={undoToast.onDismiss}
            aria-label="알림 닫기"
            className="p-1 rounded-lg text-[#7D97BA] hover:text-white hover:bg-[#172844] transition-colors shrink-0"
          >
            <X className="w-3.5 h-3.5" aria-hidden="true" />
          </button>
        </div>
      )}

      {/* 우측 설정 슬라이드 드로어 슬롯 */}
      {drawer}

      {/* 소셜 로그인 인앱 오버레이 모달 슬롯 */}
      {socialAuthModal}
    </div>
  );
}
