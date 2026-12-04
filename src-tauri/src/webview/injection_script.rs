//! 인앱 공고 웹뷰에 페이지 로드 전 주입할 자바스크립트(`initialization_script`) 생성 모듈.
//!
//! 1차 방어(주요 세션 쿠키 30일 연장), 2차 방어(로그인 리다이렉트 시 소셜 1회 자동 클릭),
//! 3사(사람인·잡코리아·인크루트) 이력서 자동 선택 및 최종 제출(`isTrusted`) 시 `app://job-applied`
//! Tauri 네이티브 이벤트 방출 로직을 단일 IIFE 스크립트로 조립합니다.

use serde_json::json;

use crate::models::normalize_linked_social_provider;

/// 인앱 공고 웹뷰에 주입할 초기화 자바스크립트 코드를 생성합니다.
///
/// - 목적: 공고 ID, 플랫폼, 매핑된 이력서 제목, 연동된 소셜 제공자를 안전하게 JSON 직렬화해 주입 스크립트에 바인딩합니다.
/// - 입력/인자:
///   - `job_id`: 현재 열람 중인 공고의 SQLite 기본 키
///   - `platform`: 플랫폼 식별자 (`"SARAMIN"` | `"JOBKOREA"` | `"INCRUIT"`)
///   - `resume_title`: 직무 프로필에 매핑된 제출 이력서 제목 (없으면 `None`)
///   - `linked_social_provider`: 연동된 소셜 계정 (`"NONE"` | `"KAKAO"` | `"NAVER"`)
/// - 반환값: 웹뷰 `initialization_script`에 전달할 완전한 JavaScript 문자열
pub fn build_injection_script(
    job_id: i64,
    platform: &str,
    resume_title: Option<&str>,
    linked_social_provider: &str,
) -> String {
    let config_json = json!({
        "jobId": job_id,
        "platform": platform.trim().to_ascii_uppercase(),
        "resumeTitle": resume_title.map(str::trim).filter(|v| !v.is_empty()),
        "socialProvider": normalize_linked_social_provider(linked_social_provider),
    })
    .to_string();

    format!(
        r#"(function () {{
    'use strict';

    // 동일 프레임 내 중복 실행을 방지합니다.
    if (window.__JOBPILOT_INJECTED__) {{
        return;
    }}
    window.__JOBPILOT_INJECTED__ = true;

    /** Rust 백엔드에서 주입한 현재 공고·프로필·소셜 설정 객체 */
    const CONFIG = {config_json};

    /** 1차 방어: 쿠키 만료 기한 연장 시간(초) = 30일(2,592,000초) */
    const COOKIE_MAX_AGE_SECONDS = 2592000;

    /** 2차 방어: 소셜 자동 로그인 1회 시도 가드용 sessionStorage 키 */
    const SILENT_LOGIN_KEY = '__silent_login_tried__';

    /** 비로그인 공고 진입 시 로그인 화면 리다이렉트 1회 가드용 sessionStorage 키 */
    const LOGIN_REDIRECT_KEY = '__jobpilot_login_redirected__';

    /** 최종 지원 제출 버튼 판별용 공백 제거 한글 키워드 목록 */
    const SUBMIT_LABEL_PATTERNS = [
        '입사지원',
        '입사지원하기',
        '즉시지원',
        '지원하기',
        '최종지원',
        '지원서제출',
        '제출',
        '제출하기',
        '지원완료',
    ];

    /** 이력서 선택 대상에서 제외해야 하는 비선택/제어 버튼 키워드 목록 */
    const EXCLUDED_ACTION_PATTERNS = [
        '미리보기',
        '수정',
        '삭제',
        '닫기',
        '취소',
        '작성',
        '추가',
        '다운로드',
        '선택완료',
        '변경하기',
    ];

    let resumeSelected = false;
    let applyReported = false;
    let applyOpenerClicked = false;
    let saraminResumeTypeClicked = false;
    let jobkoreaExpandAttempts = 0;
    let incruitChangeAttempts = 0;
    let lastIncruitClickAt = 0;

    /** 문자열의 연속 공백을 제거하고 소문자로 정규화합니다. */
    function normalizeText(value) {{
        return String(value || '').replace(/\s+/g, '').toLowerCase();
    }}

    /** 우측 상단에 비침투형 상태 토스트 알림을 표시합니다. */
    function showToast(message) {{
        try {{
            if (!document.body) return;
            const existing = document.getElementById('jobpilot-webview-toast');
            if (existing) existing.remove();
            const toast = document.createElement('div');
            toast.id = 'jobpilot-webview-toast';
            toast.textContent = '[JobPilot] ' + message;
            toast.style.cssText = [
                'position:fixed',
                'top:16px',
                'right:16px',
                'z-index:2147483647',
                'background:rgba(15,23,42,0.92)',
                'color:#e2e8f0',
                'border:1px solid rgba(56,189,248,0.45)',
                'border-radius:10px',
                'padding:10px 14px',
                'font-size:13px',
                'font-weight:600',
                'box-shadow:0 10px 25px rgba(0,0,0,0.35)',
                'pointer-events:none',
            ].join(';');
            document.body.appendChild(toast);
            setTimeout(() => {{
                if (toast.parentNode) toast.remove();
            }}, 3500);
        }} catch (_err) {{
            // 토스트 렌더링 실패는 본 흐름에 영향을 주지 않습니다.
        }}
    }}

    /**
     * 1차 방어: 현재 도메인에서 접근 가능한 세션 쿠키의 만료 기한을 +30일(Max-Age=2592000)로 연장합니다.
     */
    function extendSessionCookies() {{
        try {{
            const rawCookie = document.cookie;
            if (!rawCookie) return;
            const pairs = rawCookie.split(';');
            for (const pair of pairs) {{
                const eqIdx = pair.indexOf('=');
                if (eqIdx <= 0) continue;
                const name = pair.slice(0, eqIdx).trim();
                const value = pair.slice(eqIdx + 1).trim();
                if (!name || name.length > 128) continue;
                document.cookie =
                    name +
                    '=' +
                    value +
                    '; Max-Age=' +
                    COOKIE_MAX_AGE_SECONDS +
                    '; Path=/; SameSite=Lax';
            }}
        }} catch (_err) {{
            // 쿠키 접근 제한 페이지에서는 조용히 건너뜁니다.
        }}
    }}

    /**
     * 현재 URL이 채용 플랫폼의 로그인/인증 리다이렉트 페이지인지 판별합니다.
     */
    function isLoginPageUrl(urlString) {{
        const lower = String(urlString || '').toLowerCase();
        return (
            lower.includes('/login') ||
            lower.includes('/auth') ||
            lower.includes('member/login') ||
            lower.includes('login.asp')
        );
    }}

    /**
     * 2차 방어: 로그인 페이지로 리다이렉트된 경우 연동된 소셜 계정 버튼을 1회만 자동 클릭합니다.
     * - 무한 루프 방지를 위해 실제 가시적 소셜 버튼을 클릭할 때만 sessionStorage.__silent_login_tried__ 플래그를 기록합니다.
     */
    function findVisibleSocialLoginButton(provider) {{
        const isKakao = provider === 'KAKAO';
        const prioritySelectors = isKakao
            ? [
                  '#btnKkLogin',
                  '#btn_kakao_login',
                  'a[href*="kakao" i]',
                  'button[onclick*="kakao" i]',
                  'a[onclick*="kakao" i]',
                  '[data-sns*="kakao" i]',
                  '[data-type="KK" i]',
                  '.btn_kakao',
                  '.sns_kakao',
              ]
            : [
                  '#btnNvLogin',
                  '#btn_naver_login',
                  'a[href*="naver" i]',
                  'button[onclick*="naver" i]',
                  'a[onclick*="naver" i]',
                  '[data-sns*="naver" i]',
                  '[data-type="NV" i]',
                  '.btn_naver',
                  '.sns_naver',
              ];

        const excludedWords = ['회원가입', '가입', '안내', '찾기', '약관', '블로그', '카페'];
        const isValidSocialCandidate = (el) => {{
            if (!isVisibleElement(el)) return false;
            const text = normalizeText(el.innerText || el.textContent || '');
            if (excludedWords.some((w) => text.includes(w))) return false;
            return true;
        }};

        for (const selector of prioritySelectors) {{
            try {{
                const matches = document.querySelectorAll(selector);
                for (const el of matches) {{
                    if (isValidSocialCandidate(el)) {{
                        return el;
                    }}
                }}
            }} catch (_err) {{
                // 일부 구형 셀렉터 엔진 호환성 예외 무시
            }}
        }}

        const targetTokens = isKakao ? ['카카오', 'kakao'] : ['네이버', 'naver'];
        const candidates = document.querySelectorAll(
            'a, button, [role="button"], input[type="button"], input[type="submit"]'
        );
        for (const el of candidates) {{
            if (!isValidSocialCandidate(el)) continue;
            const imgMeta = Array.from(el.querySelectorAll('img'))
                .map((img) => [img.alt, img.title, img.src, img.className].join(' '))
                .join(' ');
            const haystack = [
                el.innerText,
                el.textContent,
                el.getAttribute('title'),
                el.getAttribute('aria-label'),
                el.getAttribute('alt'),
                el.getAttribute('href'),
                el.getAttribute('onclick'),
                el.className,
                el.id,
                imgMeta,
            ]
                .join(' ')
                .toLowerCase();
            if (targetTokens.some((tok) => haystack.includes(tok))) {{
                return el;
            }}
        }}
        return null;
    }}

    function trySocialSilentRefresh(attempt = 0) {{
        try {{
            const currentUrl = window.location.href;
            if (!isLoginPageUrl(currentUrl)) {{
                // 로그인 완료 후 공고 상세 페이지 등으로 복귀하면 다음 만료 대비를 위해 플래그를 초기화합니다.
                if (sessionStorage.getItem(SILENT_LOGIN_KEY)) {{
                    sessionStorage.removeItem(SILENT_LOGIN_KEY);
                }}
                return;
            }}

            if (CONFIG.socialProvider !== 'KAKAO' && CONFIG.socialProvider !== 'NAVER') {{
                return;
            }}

            if (sessionStorage.getItem(SILENT_LOGIN_KEY) === 'true') {{
                return;
            }}

            const btn = findVisibleSocialLoginButton(CONFIG.socialProvider);
            if (!btn) {{
                if (attempt < 6) {{
                    setTimeout(() => trySocialSilentRefresh(attempt + 1), 400);
                }}
                return;
            }}

            sessionStorage.setItem(SILENT_LOGIN_KEY, 'true');
            showToast(
                (CONFIG.socialProvider === 'KAKAO' ? '카카오' : '네이버') +
                    ' 계정으로 자동 재인증을 시도합니다.'
            );
            setTimeout(() => {{
                btn.click();
            }}, 200);
        }} catch (_err) {{
            // sessionStorage 차단 환경에서는 수동 로그인을 허용합니다.
        }}
    }}

    /** 요소가 화면에 실제로 보이는 상태인지 판별합니다. */
    function isVisibleElement(el) {{
        if (!el || !(el instanceof Element)) return false;
        const style = window.getComputedStyle(el);
        if (style.display === 'none' || style.visibility === 'hidden' || style.opacity === '0') {{
            return false;
        }}
        const rect = el.getBoundingClientRect();
        return rect.width > 0 && rect.height > 0;
    }}

    /** 요소의 라벨이 최종 제출 버튼인지 판별합니다. (안전 가드레일: 자동 클릭 절대 금지) */
    function isFinalSubmitElement(el) {{
        if (!el) return false;
        const text = normalizeText(
            el.innerText || el.textContent || el.value || el.getAttribute('aria-label') || ''
        );
        if (!text) return false;
        return SUBMIT_LABEL_PATTERNS.some((pattern) => text.includes(pattern));
    }}

    /** 공고 상세 페이지에서 [입사지원]/[즉시지원]/[바로지원] 열기 버튼을 1회 클릭합니다. */
    function tryClickApplyOpener() {{
        if (applyOpenerClicked || isLoginPageUrl(window.location.href)) return;
        const openerTokens = ['입사지원', '즉시지원', '바로지원'];
        const buttons = document.querySelectorAll('a, button');
        for (const btn of buttons) {{
            if (!isVisibleElement(btn)) continue;
            const text = normalizeText(btn.innerText || btn.textContent);
            if (!text || text.length > 16) continue;
            if (EXCLUDED_ACTION_PATTERNS.some((ex) => text.includes(ex))) continue;
            // 이미 모달 내부에 있는 최종 제출 버튼은 건드리지 않습니다.
            if (btn.closest('.c-up-layer-in, .layer_apply, #applyLayer, .apply-modal')) continue;
            if (openerTokens.some((tok) => text.includes(tok))) {{
                applyOpenerClicked = true;
                btn.click();
                return;
            }}
        }}
    }}

    /**
     * 매핑된 이력서 제목과 일치하는 라디오/라벨/항목을 찾아 자동 선택합니다.
     * - 주의: 최종 제출 버튼은 절대 클릭하지 않습니다.
     */
    function trySelectMappedResume() {{
        if (resumeSelected || !CONFIG.resumeTitle) return;
        const targetNorm = normalizeText(CONFIG.resumeTitle);
        if (!targetNorm) return;

        // 1) 사람인 지원 양식 선택 버튼([사람인 이력서로 지원]) 선행 클릭
        if (CONFIG.platform === 'SARAMIN' && !saraminResumeTypeClicked) {{
            const typeBtns = document.querySelectorAll('button, a');
            for (const btn of typeBtns) {{
                const text = normalizeText(btn.innerText || btn.textContent);
                if (text.includes('사람인이력서로지원') && isVisibleElement(btn)) {{
                    saraminResumeTypeClicked = true;
                    btn.click();
                    return;
                }}
            }}
        }}

        // 2) 잡코리아 [이력서 변경] 아코디언 열기
        if (CONFIG.platform === 'JOBKOREA' && jobkoreaExpandAttempts < 5) {{
            const btns = document.querySelectorAll('button, a');
            for (const btn of btns) {{
                const text = normalizeText(btn.innerText || btn.textContent);
                if (text === '이력서변경' && isVisibleElement(btn)) {{
                    jobkoreaExpandAttempts += 1;
                    btn.click();
                    break;
                }}
            }}
        }}

        // 3) 인크루트 [이력서 변경] 모달 열기 (1.2초 MutationObserver 연타 방지 쿨다운 가드)
        if (CONFIG.platform === 'INCRUIT' && incruitChangeAttempts < 5) {{
            const modalVisible = document.querySelector('.c-up-layer-in input[name="appLayerResume"]');
            if (!modalVisible) {{
                const now = Date.now();
                if (now - lastIncruitClickAt >= 1200) {{
                    const btns = document.querySelectorAll('button, a');
                    for (const btn of btns) {{
                        const text = normalizeText(btn.innerText || btn.textContent);
                        if (text === '이력서변경' && isVisibleElement(btn)) {{
                            lastIncruitClickAt = now;
                            incruitChangeAttempts += 1;
                            btn.click();
                            return;
                        }}
                    }}
                }}
            }}
        }}

        // 4) 공통 이력서 목록(label / li / .rquickbanner-form-box / radio) 매칭 및 선택
        const candidateContainers = document.querySelectorAll(
            '.rquickbanner-form-box, .resume-item, .list-resume li, label, [role="radio"]'
        );
        for (const container of candidateContainers) {{
            const textNorm = normalizeText(container.innerText || container.textContent);
            if (!textNorm || !textNorm.includes(targetNorm)) continue;
            if (isFinalSubmitElement(container)) continue;

            const radio =
                container.querySelector('input[type="radio"], input[type="checkbox"]') ||
                (container.tagName === 'LABEL' && container.getAttribute('for')
                    ? document.getElementById(container.getAttribute('for'))
                    : null);

            if (radio) {{
                if (!radio.checked) {{
                    radio.click();
                }}
                resumeSelected = true;
                showToast('이력서 자동 선택 완료: ' + CONFIG.resumeTitle);
                return;
            }}

            if (!EXCLUDED_ACTION_PATTERNS.some((ex) => textNorm.includes(ex))) {{
                container.click();
                resumeSelected = true;
                showToast('이력서 자동 선택 완료: ' + CONFIG.resumeTitle);
                return;
            }}
        }}
    }}

    /**
     * 사용자가 최종 제출 버튼을 직접 클릭(isTrusted === true)했을 때
     * Tauri 네이티브 이벤트('app://job-applied')를 방출해 메인 창 UI와 DB를 즉시 갱신합니다.
     */
    function bindSubmitDetection() {{
        document.addEventListener(
            'click',
            (event) => {{
                if (applyReported || !event.isTrusted) return;
                const target =
                    event.target instanceof Element
                        ? event.target.closest('button, a, input[type="submit"], input[type="button"]')
                        : null;
                if (!target || !isFinalSubmitElement(target)) return;

                applyReported = true;
                const emitFn =
                    window.__TAURI__ &&
                    window.__TAURI__.event &&
                    typeof window.__TAURI__.event.emit === 'function'
                        ? window.__TAURI__.event.emit
                        : null;

                if (emitFn) {{
                    emitFn('app://job-applied', {{ jobId: CONFIG.jobId }}).catch(() => {{}});
                }}
                showToast('지원 완료 상태를 JobPilot에 동기화했습니다.');
            }},
            true
        );
    }}

    /**
     * 비로그인 상태로 공고 상세 페이지에 진입한 경우 해당 채용 사이트 로그인 화면으로 이동합니다.
     * - 무한 리다이렉트 방지를 위해 sessionStorage.__jobpilot_login_redirected__ 1회 가드를 사용합니다.
     */
    function tryRedirectToLoginIfLoggedOut() {{
        try {{
            const currentUrl = window.location.href;
            if (isLoginPageUrl(currentUrl)) {{
                return;
            }}
            if (sessionStorage.getItem(LOGIN_REDIRECT_KEY) === '1') {{
                return;
            }}

            const hasLogoutLink = Boolean(
                document.querySelector('a[href*="logout" i], button[data-action*="logout" i]')
            );
            if (hasLogoutLink) {{
                return;
            }}

            const encodedReturn = encodeURIComponent(currentUrl);
            let loginTarget = '';

            if (CONFIG.platform === 'SARAMIN') {{
                const loginEl = document.querySelector(
                    'a[href*="/zf_user/auth"], a[href*="/zf_user/login"]'
                );
                if (loginEl) {{
                    loginTarget = 'https://www.saramin.co.kr/zf_user/auth?url=' + encodedReturn;
                }}
            }} else if (CONFIG.platform === 'JOBKOREA') {{
                const loginEl = document.querySelector(
                    'a[href*="/Login/Login_Tot.asp"], a[href*="/Login/"]'
                );
                if (loginEl && normalizeText(loginEl.textContent).includes('로그인')) {{
                    loginTarget = 'https://www.jobkorea.co.kr/Login/Login_Tot.asp?re_url=' + encodedReturn;
                }}
            }} else if (CONFIG.platform === 'INCRUIT') {{
                const loginEl = document.querySelector(
                    'a[href*="login.asp" i], a[href*="edit.incruit.com/login" i]'
                );
                if (loginEl && normalizeText(loginEl.textContent).includes('로그인')) {{
                    loginTarget = 'https://edit.incruit.com/login/login.asp?gotoURL=' + encodedReturn;
                }}
            }}

            if (loginTarget) {{
                sessionStorage.setItem(LOGIN_REDIRECT_KEY, '1');
                showToast('비로그인 상태가 감지되어 로그인 화면으로 이동합니다.');
                window.location.href = loginTarget;
            }}
        }} catch (_err) {{
            // 스토리지 접근 제한 시 기존 흐름을 유지합니다.
        }}
    }}

    function runLifecycleTick() {{
        extendSessionCookies();
        trySocialSilentRefresh();
        tryClickApplyOpener();
        trySelectMappedResume();
    }}

    function bootstrap() {{
        bindSubmitDetection();
        runLifecycleTick();
        setTimeout(tryRedirectToLoginIfLoggedOut, 450);

        // 동적 모달/SPA 렌더링 감시용 MutationObserver 등록
        if (document.documentElement) {{
            const observer = new MutationObserver(() => {{
                trySelectMappedResume();
            }});
            observer.observe(document.documentElement, {{
                childList: true,
                subtree: true,
            }});
        }}

        // 주기적으로 쿠키 만료 기한(+30일)을 연장합니다.
        setInterval(extendSessionCookies, 30000);
    }}

    if (document.readyState === 'loading') {{
        document.addEventListener('DOMContentLoaded', bootstrap, {{ once: true }});
    }} else {{
        bootstrap();
    }}
}})();"#,
        config_json = config_json
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `build_injection_script`가 공고 ID, 이력서 제목, 소셜 제공자, 쿠키 30일 연장 및 `app://job-applied` 코드를 포함하는지 검증합니다.
    #[test]
    fn build_injection_script_embeds_config_and_guards() {
        let script = build_injection_script(42, "INCRUIT", Some("이력서 풀스택 개발자"), "kakao");

        assert!(script.contains("\"jobId\":42"));
        assert!(script.contains("\"platform\":\"INCRUIT\""));
        assert!(script.contains("\"resumeTitle\":\"이력서 풀스택 개발자\""));
        assert!(script.contains("\"socialProvider\":\"KAKAO\""));
        assert!(script.contains("2592000"));
        assert!(script.contains("__silent_login_tried__"));
        assert!(script.contains("__jobpilot_login_redirected__"));
        assert!(script.contains("app://job-applied"));
        assert!(script.contains("event.isTrusted"));
    }
}
