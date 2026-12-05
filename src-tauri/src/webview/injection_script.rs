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
    const LOGIN_REDIRECT_KEY = '__jobpilot_login_redirected_' + CONFIG.jobId;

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
    let saraminChangeAttempts = 0;
    let incruitChangeAttempts = 0;
    let lastIncruitClickAt = 0;

    /** 문자열의 연속 공백을 제거하고 소문자로 정규화합니다. */
    function normalizeText(value) {{
        return String(value || '').replace(/\s+/g, '').toLowerCase();
    }}

    /** 우측 상단에 상태별('working' | 'ready' | 'info') 토스트 알림을 표시합니다. */
    function showToast(message, variant = 'info') {{
        try {{
            if (!document.body) return;
            const existing = document.getElementById('jobpilot-webview-toast');
            if (existing) existing.remove();
            const toast = document.createElement('div');
            toast.id = 'jobpilot-webview-toast';

            const isWorking = variant === 'working';
            const isReady = variant === 'ready';
            const prefix = isWorking ? '⏳ ' : isReady ? '✅ ' : '';
            const borderColor = isWorking
                ? 'rgba(251,191,36,0.65)'
                : isReady
                  ? 'rgba(52,211,153,0.7)'
                  : 'rgba(56,189,248,0.45)';
            const textColor = isWorking
                ? '#fde68a'
                : isReady
                  ? '#a7f3d0'
                  : '#e2e8f0';
            const durationMs = isReady ? 6500 : isWorking ? 5000 : 3500;

            toast.textContent = prefix + '[JobPilot] ' + message;
            toast.style.cssText = [
                'position:fixed',
                'top:16px',
                'right:16px',
                'z-index:2147483647',
                'background:rgba(15,23,42,0.95)',
                'color:' + textColor,
                'border:1px solid ' + borderColor,
                'border-radius:10px',
                'padding:10px 14px',
                'font-size:13px',
                'font-weight:600',
                'box-shadow:0 10px 25px rgba(0,0,0,0.45)',
                'pointer-events:none',
            ].join(';');
            document.body.appendChild(toast);
            setTimeout(() => {{
                if (toast.parentNode) toast.remove();
            }}, durationMs);
        }} catch (_err) {{
            // 토스트 렌더링 실패는 본 흐름에 영향을 주지 않습니다.
        }}
    }}

    /**
     * 1차 방어: 로그인된 상태에서만 현재 도메인의 주요 세션 쿠키 만료 기한을 +30일(Max-Age=2592000)로 연장합니다.
     * - 루트 도메인(Domain=.jobkorea.co.kr 등)을 명시해 호스트 전용 중복 쿠키 생성을 방지합니다.
     */
    function extendSessionCookies() {{
        try {{
            if (isLoginPageUrl(window.location.href)) return;
            const rawCookie = document.cookie;
            if (!rawCookie) return;
            const host = window.location.hostname.toLowerCase();
            const rootDomain = host.endsWith('jobkorea.co.kr')
                ? '.jobkorea.co.kr'
                : host.endsWith('saramin.co.kr')
                  ? '.saramin.co.kr'
                  : host.endsWith('incruit.com')
                    ? '.incruit.com'
                    : '';
            const domainAttr = rootDomain ? '; Domain=' + rootDomain : '';
            const pairs = rawCookie.split(';');
            for (const pair of pairs) {{
                const eqIdx = pair.indexOf('=');
                if (eqIdx <= 0) continue;
                const name = pair.slice(0, eqIdx).trim();
                const value = pair.slice(eqIdx + 1).trim();
                if (!name || name.length > 128) continue;
                const lowerName = name.toLowerCase();
                if (
                    lowerName.startsWith('_ga') ||
                    lowerName.startsWith('_gid') ||
                    lowerName.includes('csrf') ||
                    lowerName.includes('token') ||
                    lowerName.includes('state')
                ) {{
                    continue;
                }}
                document.cookie =
                    name +
                    '=' +
                    value +
                    '; Max-Age=' +
                    COOKIE_MAX_AGE_SECONDS +
                    domainAttr +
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
                  '#btnKaLogin',
                  'a.sl_kakao[data-provider="kakao"]',
                  '#kakao_signin_btn',
                  '#btnKkLogin',
                  '#btn_kakao_login',
                  'section.login-social a.kakao',
                  'a[href*="kakao" i]',
                  'button[onclick*="kakao" i]',
                  'a[onclick*="kakao" i]',
                  '[data-provider="kakao" i]',
                  '[data-sns*="kakao" i]',
              ]
            : [
                  '#btnNvLogin',
                  'a.sl_naver[data-provider="naver"]',
                  '#naver_signin_btn',
                  '#btn_naver_login',
                  'section.login-social a.naver',
                  'a[href*="naver" i]',
                  'button[onclick*="naver" i]',
                  'a[onclick*="naver" i]',
                  '[data-provider="naver" i]',
                  '[data-sns*="naver" i]',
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

    /**
     * 로그인 페이지에서 '로그인 상태 유지 / 로그인 유지' 체크박스가 미체크 상태면 자동으로 체크합니다.
     * - 대상: 네이버(#loginStay), 사람인(#autologin), 인크루트(#keepLogIn)
     */
    function ensureKeepLoginChecked() {{
        try {{
            const selectors = ['#loginStay', '#autologin', '#keepLogIn'];
            for (const selector of selectors) {{
                const checkbox = document.querySelector(selector);
                if (!checkbox || !(checkbox instanceof HTMLInputElement)) continue;
                const isChecked =
                    checkbox.checked ||
                    checkbox.getAttribute('aria-checked') === 'true';
                if (isChecked) continue;

                const label = document.querySelector('label[for="' + checkbox.id + '"]');
                if (label && isVisibleElement(label)) {{
                    label.click();
                }} else {{
                    checkbox.click();
                }}
            }}
        }} catch (_err) {{
            // 체크박스 접근 예외는 무시합니다.
        }}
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
                    ' 자동 재인증 중입니다. 잠시만 기다려 주세요...',
                'working'
            );
            setTimeout(() => {{
                btn.click();
            }}, 350);
        }} catch (_err) {{
            // sessionStorage 차단 환경에서는 수동 로그인을 허용합니다.
        }}
    }}

    /** 요소가 화면에 실제로 보이는 상태인지 판별합니다. */
    function isVisibleElement(el) {{
        if (!el || el.nodeType !== 1) return false;
        const view = (el.ownerDocument && el.ownerDocument.defaultView) || window;
        const style = view.getComputedStyle(el);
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

        // 잡코리아는 메인 JobInfo 카드 내부 ApplyButton만 대상으로 삼아 하단 추천 공고 오클릭을 방지합니다.
        if (CONFIG.platform === 'JOBKOREA') {{
            const mainApplyBtn = document.querySelector(
                '[data-sentry-component="JobInfo"] [data-sentry-component="ApplyButton"]'
            );
            if (!mainApplyBtn || !isVisibleElement(mainApplyBtn)) return;
            const text = normalizeText(mainApplyBtn.innerText || mainApplyBtn.textContent);
            if (!text || text.includes('홈페이지')) {{
                // 홈페이지 지원 공고는 자동 클릭하지 않고 사용자 확인에 맡깁니다.
                applyOpenerClicked = true;
                showToast(
                    '홈페이지 지원 공고입니다. 내용을 확인하고 직접 지원해 주세요.',
                    'ready'
                );
                return;
            }}
            if (text.includes('즉시지원') || text.includes('입사지원') || text.includes('바로지원')) {{
                applyOpenerClicked = true;
                showToast(
                    '지원 창을 열고 이력서를 선택하는 중입니다. 잠시만 기다려 주세요...',
                    'working'
                );
                mainApplyBtn.click();
            }}
            return;
        }}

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
                showToast(
                    '지원 창을 열고 이력서를 선택하는 중입니다. 잠시만 기다려 주세요...',
                    'working'
                );
                btn.click();
                return;
            }}
        }}
    }}

    /**
     * 매핑된 이력서 제목과 일치하는 라디오/라벨/항목을 찾아 자동 선택합니다.
     * - 주의: 최종 제출 버튼은 절대 클릭하지 않습니다.
     */
    /** 동일 출처(Same-Origin) iframe 내부 문서까지 포함해 접근 가능한 모든 Document 목록을 반환합니다. */
    function getSearchDocuments() {{
        const docs = [document];
        const iframes = document.querySelectorAll('iframe');
        for (const frame of iframes) {{
            try {{
                const childDoc = frame.contentDocument || (frame.contentWindow && frame.contentWindow.document);
                if (childDoc && childDoc.documentElement && !docs.includes(childDoc)) {{
                    docs.push(childDoc);
                }}
            }} catch (_err) {{
                // 교차 출처(Cross-Origin) iframe(광고/구글 로그인 등)은 건너뜁니다.
            }}
        }}
        return docs;
    }}

    /** 새로 발견된 동일 출처 iframe 문서에도 제출 감지 및 DOM 감시를 연결합니다. */
    const observedDocs = new WeakSet();
    const observedFrames = new WeakSet();
    function ensureDocumentObservers(onMutation) {{
        for (const doc of getSearchDocuments()) {{
            const frames = doc.querySelectorAll('iframe');
            for (const frame of frames) {{
                if (observedFrames.has(frame)) continue;
                observedFrames.add(frame);
                frame.addEventListener('load', () => {{
                    ensureDocumentObservers(onMutation);
                    onMutation();
                }});
            }}
            if (observedDocs.has(doc)) continue;
            observedDocs.add(doc);
            bindSubmitDetectionForDoc(doc);
            if (doc.documentElement) {{
                const obs = new MutationObserver(onMutation);
                obs.observe(doc.documentElement, {{ childList: true, subtree: true }});
            }}
        }}
    }}

    function trySelectMappedResume() {{
        if (resumeSelected || !CONFIG.resumeTitle) return;
        const targetNorm = normalizeText(CONFIG.resumeTitle);
        if (!targetNorm) return;

        const docs = getSearchDocuments();

        // 1) 사람인 전용: .wrap_global_apply 내부 현재 이력서 확인 -> 불일치 시 [이력서 변경] 클릭 -> 목록에서 선택
        if (CONFIG.platform === 'SARAMIN') {{
            for (const doc of docs) {{
                const applyRoot = doc.querySelector('.wrap_global_apply');
                if (!applyRoot) continue;

                // 1-a) [사람인 이력서로 지원] 양식 선택 화면인 경우 선행 클릭
                if (!saraminResumeTypeClicked) {{
                    const typeBtns = applyRoot.querySelectorAll('button, a');
                    for (const btn of typeBtns) {{
                        const text = normalizeText(btn.innerText || btn.textContent);
                        if (text.includes('사람인이력서로지원') && isVisibleElement(btn)) {{
                            saraminResumeTypeClicked = true;
                            btn.click();
                            return;
                        }}
                    }}
                }}

                // 1-b) 현재 선택된 이력서(.title_resume)가 목표와 이미 일치하면 바로 완료 처리
                const currentTitleEl = applyRoot.querySelector('.box_round_shadow .title_resume');
                if (currentTitleEl && isVisibleElement(currentTitleEl)) {{
                    const currentNorm = normalizeText(currentTitleEl.textContent);
                    if (currentNorm && currentNorm.includes(targetNorm)) {{
                        resumeSelected = true;
                        showToast(
                            '이력서 선택 완료(' + CONFIG.resumeTitle + ')! 내용을 확인하고 직접 지원해 주세요.',
                            'ready'
                        );
                        return;
                    }}
                }}

                // 1-c) 이력서 변경 레이어(.layer_second)가 열려 있으면 목표 라디오 선택 후 [이력서 선택 완료] 클릭
                const layerSecond = applyRoot.querySelector('.layer_second');
                if (layerSecond && isVisibleElement(layerSecond)) {{
                    const layerItems = layerSecond.querySelectorAll('ul.list_resume li, .list_resume li, .resume_list li');
                    for (const item of layerItems) {{
                        if (isFinalSubmitElement(item)) continue;
                        const itemNorm = normalizeText(item.innerText || item.textContent);
                        if (!itemNorm || !itemNorm.includes(targetNorm)) continue;

                        const radio = item.querySelector('input[type="radio"], input[type="checkbox"]');
                        const lbl = item.querySelector('label');
                        if (radio) {{
                            if (!radio.checked) {{
                                radio.click();
                                if (!radio.checked && lbl) lbl.click();
                            }}
                        }} else if (lbl) {{
                            lbl.click();
                        }} else {{
                            item.click();
                        }}

                        const confirmBtns = layerSecond.querySelectorAll('.area_btns button, button, a');
                        for (const cBtn of confirmBtns) {{
                            if (isFinalSubmitElement(cBtn)) continue;
                            const cText = normalizeText(cBtn.innerText || cBtn.textContent);
                            if (
                                (cText.includes('이력서선택완료') ||
                                    cText === '선택완료' ||
                                    cText === '변경완료' ||
                                    cText === '확인') &&
                                isVisibleElement(cBtn)
                            ) {{
                                console.log('[JobPilot][Resume][SARAMIN] 이력서 선택 완료 클릭:', cText);
                                cBtn.click();
                                resumeSelected = true;
                                showToast(
                                    '이력서 선택 완료(' + CONFIG.resumeTitle + ')! 내용을 확인하고 직접 지원해 주세요.',
                                    'ready'
                                );
                                return;
                            }}
                        }}

                        // 아직 확인 버튼이 렌더링되지 않았으면 재시도
                        setTimeout(trySelectMappedResume, 300);
                        return;
                    }}
                }}

                // 1-d) 아직 이력서 변경 목록이 안 열렸으면 [이력서 변경] 버튼 클릭
                if (saraminChangeAttempts < 6) {{
                    const headBtns = applyRoot.querySelectorAll('.box_round_shadow .box_head button, .box_head button, button');
                    for (const btn of headBtns) {{
                        if (isFinalSubmitElement(btn)) continue;
                        const text = normalizeText(btn.innerText || btn.textContent);
                        if (text.includes('이력서변경') && isVisibleElement(btn)) {{
                            saraminChangeAttempts += 1;
                            console.log('[JobPilot][Resume][SARAMIN] 이력서 변경 버튼 클릭:', saraminChangeAttempts);
                            btn.click();
                            setTimeout(trySelectMappedResume, 400);
                            return;
                        }}
                    }}
                    // Vue 마운트 직후 버튼이 아직 안 보일 수 있으므로 재시도
                    saraminChangeAttempts += 1;
                    setTimeout(trySelectMappedResume, 400);
                }}
            }}
        }}

        // 2) 잡코리아 전용: .dev-jobkorea-resume 섹션 확인 -> [변경] 클릭 -> 라디오 선택 -> [변경하기] 클릭
        if (CONFIG.platform === 'JOBKOREA') {{
            for (const doc of docs) {{
                const resumeSection = doc.querySelector('.dev-jobkorea-resume');
                const currentResumeEl = (resumeSection || doc).querySelector(
                    '.section-content .resume-name'
                );
                const optionWrapper = (resumeSection || doc).querySelector('.option-wrapper');
                const isOptionOpen = optionWrapper ? isVisibleElement(optionWrapper) : false;
                const changeBtn = (resumeSection || doc).querySelector(
                    'button.dev-jobkorea-resume-change, button.dev-btn-change'
                );

                if (resumeSection || currentResumeEl || changeBtn) {{
                    console.log('[JobPilot][Resume][JOBKOREA] DOM 상태:', {{
                        hasResumeSection: Boolean(resumeSection),
                        currentResumeText: currentResumeEl ? currentResumeEl.textContent?.trim() : null,
                        hasOptionWrapper: Boolean(optionWrapper),
                        isOptionOpen,
                        hasChangeBtn: Boolean(changeBtn),
                        changeBtnVisible: changeBtn ? isVisibleElement(changeBtn) : false,
                        jobkoreaExpandAttempts,
                    }});
                }}

                if (currentResumeEl) {{
                    const currentNorm = normalizeText(currentResumeEl.textContent);
                    if (currentNorm && currentNorm.includes(targetNorm)) {{
                        resumeSelected = true;
                        showToast(
                            '이력서 선택 완료(' + CONFIG.resumeTitle + ')! 내용을 확인하고 직접 지원해 주세요.',
                            'ready'
                        );
                        return;
                    }}
                }}

                if (!isOptionOpen && jobkoreaExpandAttempts < 6) {{
                    if (changeBtn && isVisibleElement(changeBtn)) {{
                        jobkoreaExpandAttempts += 1;
                        console.log('[JobPilot][Resume][JOBKOREA] 변경 버튼 클릭:', jobkoreaExpandAttempts);
                        changeBtn.click();
                        setTimeout(trySelectMappedResume, 350);
                        return;
                    }}
                }}

                if (isOptionOpen && optionWrapper) {{
                    const radios = optionWrapper.querySelectorAll(
                        'input[name="R_No_radio"], input[type="radio"]'
                    );
                    console.log(
                        '[JobPilot][Resume][JOBKOREA] 라디오 후보:',
                        Array.from(radios).map((r) => ({{
                            id: r.id,
                            dataTitle: r.getAttribute('data-title'),
                        }}))
                    );
                    for (const radio of radios) {{
                        const dataTitle = normalizeText(radio.getAttribute('data-title') || '');
                        const labelEl =
                            radio.id && optionWrapper.querySelector('label[for="' + radio.id + '"]')
                                ? optionWrapper.querySelector('label[for="' + radio.id + '"]')
                                : radio.closest('label');
                        const labelNorm = normalizeText(labelEl ? labelEl.textContent : '');
                        const candidate = dataTitle || labelNorm;
                        if (!candidate || !candidate.includes(targetNorm)) continue;

                        if (!radio.checked) {{
                            if (labelEl && isVisibleElement(labelEl)) {{
                                labelEl.click();
                            }} else {{
                                radio.click();
                            }}
                        }}
                        const applyChangeBtn = optionWrapper.querySelector(
                            '.dev-btn-submit-change, .btn-submit-change'
                        );
                        if (applyChangeBtn && isVisibleElement(applyChangeBtn)) {{
                            applyChangeBtn.click();
                        }}
                        resumeSelected = true;
                        showToast(
                            '이력서 선택 완료(' + CONFIG.resumeTitle + ')! 내용을 확인하고 직접 지원해 주세요.',
                            'ready'
                        );
                        return;
                    }}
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

        // 4) 공통 이력서 목록(label / li / .rquickbanner-form-box / radio) 매칭 및 선택 (동일 출처 iframe 내부 포함)
        for (const doc of docs) {{
            const candidateContainers = doc.querySelectorAll(
                '.rquickbanner-form-box, .resume-item, .list-resume li, label, [role="radio"]'
            );
            for (const container of candidateContainers) {{
                const textNorm = normalizeText(container.innerText || container.textContent);
                if (!textNorm || !textNorm.includes(targetNorm)) continue;
                if (isFinalSubmitElement(container)) continue;

                const radio =
                    container.querySelector('input[type="radio"], input[type="checkbox"]') ||
                    (container.tagName === 'LABEL' && container.getAttribute('for')
                        ? doc.getElementById(container.getAttribute('for'))
                        : null);

                if (radio) {{
                    if (!radio.checked) {{
                        radio.click();
                    }}
                    resumeSelected = true;
                    showToast(
                        '이력서 선택 완료(' + CONFIG.resumeTitle + ')! 내용을 확인하고 직접 지원해 주세요.',
                        'ready'
                    );
                    return;
                }}

                if (!EXCLUDED_ACTION_PATTERNS.some((ex) => textNorm.includes(ex))) {{
                    container.click();
                    resumeSelected = true;
                    showToast(
                        '이력서 선택 완료(' + CONFIG.resumeTitle + ')! 내용을 확인하고 직접 지원해 주세요.',
                        'ready'
                    );
                    return;
                }}
            }}
        }}
    }}

    /**
     * 사용자가 최종 제출 버튼을 직접 클릭(isTrusted === true)했을 때
     * Tauri 네이티브 이벤트('app://job-applied')를 방출해 메인 창 UI와 DB를 즉시 갱신합니다.
     */
    function bindSubmitDetectionForDoc(doc) {{
        doc.addEventListener(
            'click',
            (event) => {{
                if (applyReported || !event.isTrusted) return;
                const target =
                    event.target && event.target.nodeType === 1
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
     * 현재 페이지의 로그인/비로그인 상태를 정확히 판별합니다.
     * - 반환값: 'LOGGED_IN' | 'LOGGED_OUT' | 'UNKNOWN'
     */
    function detectAuthState() {{
        try {{
            const currentUrl = window.location.href;
            if (isLoginPageUrl(currentUrl)) {{
                console.log('[JobPilot][Auth] LOGIN_PAGE 감지:', currentUrl);
                return 'LOGIN_PAGE';
            }}

            const logoutEl = Array.from(
                document.querySelectorAll(
                    'a, button, [role="button"]'
                )
            ).find((el) => {{
                if (!isVisibleElement(el)) return false;
                const href = (el.getAttribute('href') || '').toLowerCase();
                const onclick = (el.getAttribute('onclick') || '').toLowerCase();
                const text = normalizeText(el.textContent);
                return (
                    href.includes('logout') ||
                    onclick.includes('logout') ||
                    text.includes('로그아웃')
                );
            }});

            if (logoutEl) {{
                sessionStorage.removeItem(LOGIN_REDIRECT_KEY);
                console.log('[JobPilot][Auth] LOGGED_IN 감지 (로그아웃 요소):', {{
                    tag: logoutEl.tagName,
                    text: normalizeText(logoutEl.textContent),
                    href: logoutEl.getAttribute('href'),
                }});
                return 'LOGGED_IN';
            }}

            const loginSelector =
                CONFIG.platform === 'SARAMIN'
                    ? 'a[href*="/zf_user/auth" i], a[href*="/zf_user/login" i]'
                    : CONFIG.platform === 'JOBKOREA'
                      ? 'header[data-slot="gnb-header"] a[href*="/Login/" i], a[href*="/Login/Login_Tot.asp" i], a[href*="/Login/" i]'
                      : 'a[href*="login.asp" i], a[href*="edit.incruit.com/login" i]';

            const loginCandidates = Array.from(document.querySelectorAll(loginSelector));
            const visibleLoginEl = loginCandidates.find((el) => {{
                if (!isVisibleElement(el)) return false;
                const text = normalizeText(el.textContent);
                return text.includes('로그인');
            }});

            console.log('[JobPilot][Auth] 로그인 요소 탐색:', {{
                platform: CONFIG.platform,
                url: currentUrl,
                candidateCount: loginCandidates.length,
                matchedLogin: visibleLoginEl
                    ? {{
                          text: normalizeText(visibleLoginEl.textContent),
                          href: visibleLoginEl.getAttribute('href'),
                      }}
                    : null,
                loginRedirectFlag: sessionStorage.getItem(LOGIN_REDIRECT_KEY),
            }});

            if (visibleLoginEl) {{
                return 'LOGGED_OUT';
            }}

            return 'UNKNOWN';
        }} catch (err) {{
            console.warn('[JobPilot][Auth] 상태 판별 오류:', err);
            return 'UNKNOWN';
        }}
    }}

    /**
     * 비로그인 상태 감지 시 해당 채용 사이트 로그인 화면으로 이동합니다.
     * - 무한 리다이렉트 방지를 위해 sessionStorage.__jobpilot_login_redirected__ 1회 가드를 사용합니다.
     */
    function redirectToPlatformLogin() {{
        try {{
            const currentUrl = window.location.href;
            const encodedReturn = encodeURIComponent(currentUrl);
            let loginTarget = '';

            if (CONFIG.platform === 'SARAMIN') {{
                loginTarget = 'https://www.saramin.co.kr/zf_user/auth?url=' + encodedReturn;
            }} else if (CONFIG.platform === 'JOBKOREA') {{
                loginTarget = 'https://www.jobkorea.co.kr/Login/Login_Tot.asp?re_url=' + encodedReturn;
            }} else if (CONFIG.platform === 'INCRUIT') {{
                loginTarget = 'https://edit.incruit.com/login/login.asp?gotoURL=' + encodedReturn;
            }}

            console.log('[JobPilot][Auth] 로그인 리다이렉트 시도:', {{
                loginTarget,
                alreadyRedirected: sessionStorage.getItem(LOGIN_REDIRECT_KEY),
            }});

            if (loginTarget && sessionStorage.getItem(LOGIN_REDIRECT_KEY) !== '1') {{
                sessionStorage.setItem(LOGIN_REDIRECT_KEY, '1');
                showToast(
                    '비로그인 상태가 감지되어 로그인 화면으로 이동 중입니다. 잠시만 기다려 주세요...',
                    'working'
                );
                window.location.href = loginTarget;
            }}
        }} catch (_err) {{
            // 스토리지 접근 제한 시 기존 흐름을 유지합니다.
        }}
    }}

    function runLifecycleTick() {{
        // 로그인 확인 전에는 쿠키를 연장하지 않습니다(비로그인/리다이렉트 쿠키 연장 방지).
    }}

    function runPostAuthCheck(attempt = 0) {{
        const state = detectAuthState();
        console.log('[JobPilot][Auth] runPostAuthCheck:', {{ attempt, state }});
        if (state === 'LOGIN_PAGE') {{
            return;
        }}
        if (state === 'LOGGED_OUT') {{
            redirectToPlatformLogin();
            return;
        }}
        if (state === 'UNKNOWN' && attempt < 6) {{
            // Next.js/SPA 헤더 하이드레이션 완료 전까지 지원 버튼 클릭을 보류하고 재확인합니다.
            setTimeout(() => runPostAuthCheck(attempt + 1), 350);
            return;
        }}
        if (state === 'LOGGED_IN') {{
            extendSessionCookies();
        }}
        tryClickApplyOpener();
        trySelectMappedResume();
    }}

    function scheduleSocialRefreshAfterLoad() {{
        if (document.readyState === 'complete') {{
            setTimeout(() => trySocialSilentRefresh(0), 500);
            setTimeout(() => runPostAuthCheck(0), 400);
        }} else {{
            window.addEventListener(
                'load',
                () => {{
                    setTimeout(() => trySocialSilentRefresh(0), 500);
                    setTimeout(() => runPostAuthCheck(0), 400);
                }},
                {{ once: true }}
            );
        }}
    }}

    function bootstrap() {{
        ensureKeepLoginChecked();
        runLifecycleTick();
        scheduleSocialRefreshAfterLoad();

        // 동적 모달 및 동일 출처 iframe 렌더링 감시용 디바운스 MutationObserver 등록
        let debounceTimer = null;
        const handleMutation = () => {{
            if (debounceTimer) clearTimeout(debounceTimer);
            debounceTimer = setTimeout(() => {{
                ensureDocumentObservers(handleMutation);
                trySelectMappedResume();
            }}, 200);
        }};
        ensureDocumentObservers(handleMutation);

        // 주기적으로 로그인 상태인 경우에만 쿠키 만료 기한(+30일)을 연장합니다.
        setInterval(() => {{
            if (detectAuthState() === 'LOGGED_IN') {{
                extendSessionCookies();
            }}
        }}, 30000);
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
        assert!(script.contains("__jobpilot_login_redirected_"));
        assert!(script.contains("app://job-applied"));
        assert!(script.contains("event.isTrusted"));
    }
}
