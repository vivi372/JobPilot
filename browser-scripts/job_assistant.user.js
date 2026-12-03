// ==UserScript==
// @name         구직 비서 이력서 자동 선택기 (Job Application Assistant)
// @namespace    http://tampermonkey.net/
// @version      1.0
// @description  사람인, 잡코리아, 인크루트 입사지원 창 감지 및 직무별 이력서 자동 선택
// @author       JobPilot
// @match        https://*.saramin.co.kr/*
// @match        https://*.jobkorea.co.kr/*
// @match        https://apply.jobkorea.co.kr/*
// @match        https://*.incruit.com/*
// @match        https://apply.incruit.com/*
// @grant        GM_xmlhttpRequest
// @connect      localhost
// @run-at       document-idle
// ==/UserScript==

/**
 * JobPilot 구직 비서 브라우저 연동 유저스크립트의 진입 즉시 실행 함수(IIFE)입니다.
 *
 * - 목적: 전역 스코프 오염을 방지하면서 사람인·잡코리아·인크루트 입사지원 화면 감지,
 *   이력서 자동 선택, 토스트 알림 표시, 수동 제출 이벤트 통지를 초기화합니다.
 * - 입력/인자: 없음
 * - 반환값: 없음
 */
(function () {
    'use strict';

    /** 로컬 Axum 세션 브리지 서버 기본 주소 */
    const API_BASE_URL = 'http://localhost:3000';

    /** 우측 상단 알림 토스트 DOM 요소 고유 ID */
    const TOAST_ELEMENT_ID = 'jobpilot-assistant-toast';

    /** 토스트 자동 소멸 대기 시간(밀리초) */
    const TOAST_DURATION_MS = 4000;

    /** 최종 지원 제출 버튼 판별용 공백 제거 한글 키워드 목록 */
    const SUBMIT_LABEL_PATTERNS = [
        '입사지원',
        '입사지원하기',
        '즉시지원',
        '지원하기',
        '최종지원',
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

    /** 현재 페이지에서 이력서 자동 선택이 이미 완료되었는지 여부 */
    let resumeSelected = false;

    /** 현재 페이지에서 지원 완료 통지(`POST /api/applied`)가 이미 전송되었는지 여부 */
    let applyReported = false;

    /** 잡코리아 `[이력서 변경]` 아코디언 버튼 클릭 시도 횟수 */
    let jobkoreaExpandAttempts = 0;

    /** 인크루트 `[이력서 변경]` 버튼 클릭 시도 횟수 */
    let incruitChangeAttempts = 0;

    /** 인크루트 `[이력서 변경]` 마지막 클릭 시각 (MutationObserver 연타 방지용 쿨다운) */
    let lastIncruitClickAt = 0;

    /** 공고 상세 페이지 진입 시 `[입사지원]`/`[즉시 지원]`/`[바로지원]` 열기 버튼을 자동 클릭했는지 여부 */
    let applyOpenerClicked = false;

    /** 사람인 지원 모달에서 `[사람인 이력서로 지원]` 양식 선택 버튼을 이미 클릭했는지 여부 */
    let saraminResumeTypeClicked = false;

    /** 현재 페이지 URL에 매칭되어 활성화된 공고 세션 객체 */
    let currentSession = null;

    /** 현재 DOM 변화를 감시 중인 `MutationObserver` 인스턴스 */
    let activeDomObserver = null;

    /** 토스트 자동 제거 타이머 핸들 */
    let toastTimerId = null;

    /** 비동기 초기화 경합을 방지하기 위한 세대(generation) 카운터 */
    let initGeneration = 0;

    /** SPA/히스토리 내비게이션 감시 리스너 등록 여부 */
    let navigationWatchersRegistered = false;

    /** 마지막으로 확인한 브라우저 URL 문자열 */
    let lastObservedHref = window.location.href;

    /** 중복 클릭 리스너 등록을 방지하기 위한 제출 버튼 추적용 `WeakSet` */
    const observedSubmitElements = new WeakSet();

    /** 중복 submit 리스너 등록을 방지하기 위한 폼 요소 추적용 `WeakSet` */
    const observedForms = new WeakSet();

    /**
     * UUID 폴백 문자열의 개별 플레이스홀더(`x`, `y`)를 16진수 문자로 치환합니다.
     *
     * @param {string} ch - 치환할 템플릿 문자(`'x'` 또는 `'y'`)
     * @returns {string} 무작위 16진수 1자리 문자열
     */
    function replaceUuidPlaceholderChar(ch) {
        const rand = Math.floor(Math.random() * 16);
        const value = ch === 'x' ? rand : (rand & 0x3) | 0x8;
        return value.toString(16);
    }

    /**
     * 분산 추적용 `x-trace-id` 헤더에 사용할 고유 UUID 유사 식별자를 생성합니다.
     *
     * @returns {string} 생성된 추적 ID 문자열
     */
    function createTraceId() {
        if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
            return crypto.randomUUID();
        }
        return 'xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx'.replace(/[xy]/g, replaceUuidPlaceholderChar);
    }

    /**
     * `GM_xmlhttpRequest`를 Promise 기반으로 감싸 로컬 Axum 서버와 안전하게 HTTP 통신합니다.
     *
     * - 목적: `Content-Type: application/json` 및 `x-trace-id` 헤더를 포함해 요청을 보내고,
     *   네트워크 오류나 JSON 파싱 실패 시 예외를 던지지 않고 `null`을 반환합니다.
     *
     * @param {string} method - HTTP 메서드 (`'GET'` 또는 `'POST'`)
     * @param {string} url - 요청 대상 전체 URL
     * @param {object|null} payload - JSON 직렬화하여 전송할 요청 본문 객체
     * @param {string} traceId - 요청 추적용 `x-trace-id` 문자열
     * @returns {Promise<object|null>} 파싱된 JSON 응답 객체 또는 실패 시 `null`
     */
    function gmRequest(method, url, payload, traceId) {
        /**
         * `GM_xmlhttpRequest` 비동기 콜백 결과를 Promise로 변환합니다.
         *
         * @param {function(object|null): void} resolve - Promise 완료 콜백
         * @returns {void}
         */
        function executeGmRequest(resolve) {
            if (typeof GM_xmlhttpRequest !== 'function') {
                console.warn('[구직비서] GM_xmlhttpRequest API를 사용할 수 없습니다.');
                resolve(null);
                return;
            }

            const resolvedTraceId = traceId || createTraceId();
            let serializedBody;
            if (payload !== undefined && payload !== null) {
                try {
                    serializedBody = JSON.stringify(payload);
                } catch (serializeErr) {
                    console.warn('[구직비서] 요청 본문 직렬화 실패:', serializeErr);
                    resolve(null);
                    return;
                }
            }

            /**
             * 서버 HTTP 응답 수신 시 상태 코드 검증 및 JSON 파싱을 수행합니다.
             *
             * @param {object} response - Tampermonkey 응답 객체
             * @returns {void}
             */
            function handleGmLoad(response) {
                if (!response || response.status < 200 || response.status >= 300) {
                    console.warn(
                        '[구직비서] 서버 응답 오류:',
                        response ? response.status : 'unknown',
                        url
                    );
                    resolve(null);
                    return;
                }
                if (!response.responseText) {
                    resolve(null);
                    return;
                }
                try {
                    resolve(JSON.parse(response.responseText));
                } catch (parseErr) {
                    console.warn('[구직비서] 응답 JSON 파싱 실패:', parseErr);
                    resolve(null);
                }
            }

            /**
             * 네트워크 통신 오류 발생 시 경고를 남기고 안전하게 `null`로 완료합니다.
             *
             * @param {object} err - Tampermonkey 네트워크 오류 객체
             * @returns {void}
             */
            function handleGmError(err) {
                console.warn('[구직비서] 로컬 서버 통신 오류:', err);
                resolve(null);
            }

            /**
             * 요청 타임아웃 발생 시 경고를 남기고 안전하게 `null`로 완료합니다.
             *
             * @returns {void}
             */
            function handleGmTimeout() {
                console.warn('[구직비서] 로컬 서버 요청 시간 초과:', url);
                resolve(null);
            }

            try {
                GM_xmlhttpRequest({
                    method: method,
                    url: url,
                    headers: {
                        'Content-Type': 'application/json',
                        'x-trace-id': resolvedTraceId,
                    },
                    data: serializedBody,
                    timeout: 5000,
                    onload: handleGmLoad,
                    onerror: handleGmError,
                    ontimeout: handleGmTimeout,
                });
            } catch (invokeErr) {
                console.warn('[구직비서] GM_xmlhttpRequest 호출 예외:', invokeErr);
                resolve(null);
            }
        }

        return new Promise(executeGmRequest);
    }

    /**
     * 로컬 Axum 서버(`GET /api/active-job`)에서 현재 활성화된 구직 공고 세션을 조회합니다.
     *
     * @returns {Promise<object|null>} 활성 공고 세션 DTO 또는 조회 실패 시 `null`
     */
    async function fetchActiveJobSession() {
        return gmRequest('GET', API_BASE_URL + '/api/active-job', null, createTraceId());
    }

    /**
     * 사용자가 최종 지원 버튼을 직접 클릭했을 때 `POST /api/applied`로 지원 완료를 통지합니다.
     *
     * - 목적: 페이지/지원 건당 `applyReported` 가드를 통해 단 한 번만 완료 통지를 전송합니다.
     *
     * @param {object} session - 현재 페이지와 매칭된 활성 공고 세션 객체
     * @returns {Promise<object|null>} 서버 응답 DTO 또는 이미 보고되었거나 실패 시 `null`
     */
    async function notifyApplyCompleted(session) {
        if (applyReported || !session || !session.job_id) {
            return null;
        }
        applyReported = true;

        const payload = {
            job_id: session.job_id,
            platform: session.platform,
            external_id: session.external_id,
        };
        return gmRequest('POST', API_BASE_URL + '/api/applied', payload, createTraceId());
    }

    /**
     * 현재 호스트명 문자열을 기반으로 지원 대상 구직 플랫폼 식별자를 판별합니다.
     *
     * @param {string} hostname - 현재 페이지의 `location.hostname`
     * @returns {string|null} `'SARAMIN'`, `'JOBKOREA'`, `'INCRUIT'` 또는 미지원 도메인 시 `null`
     */
    function detectCurrentPlatform(hostname) {
        const host = String(hostname || '').trim().toLowerCase();
        if (!host) {
            return null;
        }
        if (host === 'saramin.co.kr' || host.endsWith('.saramin.co.kr')) {
            return 'SARAMIN';
        }
        if (host === 'jobkorea.co.kr' || host.endsWith('.jobkorea.co.kr')) {
            return 'JOBKOREA';
        }
        if (host === 'incruit.com' || host.endsWith('.incruit.com')) {
            return 'INCRUIT';
        }
        return null;
    }

    /**
     * 정규표현식 특수문자를 이스케이프 처리하여 리터럴 패턴 문자열을 반환합니다.
     *
     * @param {string} value - 이스케이프할 원본 문자열
     * @returns {string} 정규표현식에 안전하게 삽입할 수 있는 문자열
     */
    function escapeRegExp(value) {
        return String(value || '').replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    }

    /**
     * 대상 텍스트에 공고 식별자(`external_id`)가 토큰 경계 기준으로 정확히 포함되었는지 검사합니다.
     *
     * - 목적: 단순 `.includes('123')`가 `'12345'`에 오탐 매칭되는 현상을 방지합니다.
     *
     * @param {string} text - URL 또는 참조 경로 문자열
     * @param {string} extId - 비교할 공고 고유 식별자
     * @returns {boolean} 토큰 경계를 만족하는 일치 존재 여부
     */
    function containsTokenBoundaryId(text, extId) {
        const source = String(text || '');
        const targetId = String(extId || '').trim();
        if (!source || !targetId) {
            return false;
        }
        const boundaryPattern = new RegExp(
            '(?:^|[^0-9A-Za-z_])' + escapeRegExp(targetId) + '(?:$|[^0-9A-Za-z_])'
        );
        return boundaryPattern.test(source);
    }

    /**
     * 현재 페이지 URL과 리퍼러가 백엔드에서 받은 활성 공고 세션(`platform`, `external_id`)과 일치하는지 검증합니다.
     *
     * @param {object|null} session - `GET /api/active-job`으로 수신한 세션 객체
     * @param {string|URL} currentUrl - 현재 페이지 URL 문자열 또는 `URL` 객체
     * @param {string} referrerUrl - 현재 문서의 `document.referrer` 문자열
     * @returns {boolean} 활성 세션 공고와 현재 페이지가 일치하면 `true`, 아니면 `false`
     */
    function isMatchingActiveJob(session, currentUrl, referrerUrl) {
        if (
            !session ||
            session.has_active_job !== true ||
            !session.platform ||
            !session.external_id
        ) {
            return false;
        }

        let urlObj;
        try {
            urlObj = currentUrl instanceof URL ? currentUrl : new URL(String(currentUrl));
        } catch (urlErr) {
            return false;
        }

        const currentPlatform = detectCurrentPlatform(urlObj.hostname);
        const sessionPlatform = String(session.platform).trim().toUpperCase();
        if (!currentPlatform || currentPlatform !== sessionPlatform) {
            return false;
        }

        const extId = String(session.external_id).trim();
        if (!extId) {
            return false;
        }

        const searchParams = urlObj.searchParams;
        const href = urlObj.href;
        const pathname = urlObj.pathname || '';
        const isPopupOrFrameContext =
            window !== window.top ||
            Boolean(window.opener) ||
            /\/(apply|onpass|support|resume|jobpost_apply)/i.test(pathname) ||
            /^apply\./i.test(urlObj.hostname);

        if (currentPlatform === 'SARAMIN') {
            return (
                searchParams.get('rec_idx') === extId ||
                searchParams.get('idx') === extId ||
                containsTokenBoundaryId(href, extId) ||
                containsTokenBoundaryId(referrerUrl || '', extId) ||
                isPopupOrFrameContext
            );
        }

        if (currentPlatform === 'JOBKOREA') {
            const giReadPattern = new RegExp(
                '/GI_Read/' + escapeRegExp(extId) + '(?:$|[^0-9A-Za-z_])',
                'i'
            );
            const paramKeys = ['GI_No', 'GNo', 'gi_no', 'gno', 'giNo', 'job_id'];
            let hasMatchingParam = false;
            for (let i = 0; i < paramKeys.length; i += 1) {
                if (searchParams.get(paramKeys[i]) === extId) {
                    hasMatchingParam = true;
                    break;
                }
            }

            return (
                giReadPattern.test(pathname) ||
                hasMatchingParam ||
                containsTokenBoundaryId(href, extId) ||
                containsTokenBoundaryId(referrerUrl || '', extId) ||
                isPopupOrFrameContext
            );
        }

        if (currentPlatform === 'INCRUIT') {
            const incruitParams = ['job', 'jobno', 'anno_id', 'job_id'];
            let hasMatchingIncruitParam = false;
            for (let i = 0; i < incruitParams.length; i += 1) {
                if (searchParams.get(incruitParams[i]) === extId) {
                    hasMatchingIncruitParam = true;
                    break;
                }
            }
            return (
                hasMatchingIncruitParam ||
                containsTokenBoundaryId(href, extId) ||
                containsTokenBoundaryId(referrerUrl || '', extId) ||
                isPopupOrFrameContext
            );
        }

        return false;
    }

    /**
     * 연속된 공백/개행을 단일 공백으로 정규화하고 양끝 공백을 제거합니다.
     *
     * @param {string} text - 정규화할 원본 텍스트
     * @returns {string} 공백이 정리된 문자열
     */
    function normalizeText(text) {
        return String(text || '')
            .replace(/\s+/g, ' ')
            .trim();
    }

    /**
     * 모든 공백 문자를 제거하여 한글 버튼 라벨(`입사 지원하기` == `입사지원하기`) 비교용 문자열을 생성합니다.
     *
     * @param {string} text - 공백을 제거할 원본 텍스트
     * @returns {string} 모든 공백이 제거된 문자열
     */
    function normalizeCompactText(text) {
        return String(text || '')
            .replace(/\s+/g, '')
            .trim();
    }

    /**
     * DOM 요소가 화면에 실제로 표시되고 있는지 계산된 스타일과 렌더링 박스로 안전하게 검사합니다.
     *
     * - 목적: `position: fixed` 바텀시트·모달에서 오작동할 수 있는 `offsetParent !== null` 대신
     *   `getComputedStyle`과 `getBoundingClientRect`를 사용합니다.
     *
     * @param {Element|null} element - 가시성을 확인할 DOM 요소
     * @returns {boolean} 요소가 실제로 화면에 노출되어 있으면 `true`, 아니면 `false`
     */
    function isElementVisible(element) {
        if (!element || element.nodeType !== 1) {
            return false;
        }
        if (element.hasAttribute('hidden') || element.getAttribute('aria-hidden') === 'true') {
            return false;
        }

        const style = window.getComputedStyle(element);
        if (
            style.display === 'none' ||
            style.visibility === 'hidden' ||
            style.visibility === 'collapse' ||
            style.opacity === '0'
        ) {
            return false;
        }

        const rect = element.getBoundingClientRect();
        return rect.width > 0 && rect.height > 0;
    }

    /**
     * 요소에서 비교 가능한 라벨 후보(텍스트, `value`, `aria-label`, `title`)의 공백 제거 목록을 추출합니다.
     *
     * @param {Element} element - 라벨 후보를 추출할 DOM 요소
     * @returns {string[]} 비어 있지 않은 공백 제거 문자열 배열
     */
    function extractCompactLabels(element) {
        const candidates = [
            element.textContent,
            'value' in element ? element.value : '',
            element.getAttribute ? element.getAttribute('aria-label') : '',
            element.getAttribute ? element.getAttribute('title') : '',
        ];
        const results = [];
        for (let i = 0; i < candidates.length; i += 1) {
            const compact = normalizeCompactText(candidates[i]);
            if (compact) {
                results.push(compact);
            }
        }
        return results;
    }

    /**
     * 해당 DOM 요소가 최종 입사지원 제출 버튼인지 판별하는 단일 진실 공급원 가드레일 함수입니다.
     *
     * - 목적: `selectResumeInContainer`에서는 자동 클릭을 절대 차단하고,
     *   `attachSubmitListeners`에서는 사용자 수동 클릭(`event.isTrusted`) 감시 대상으로 식별합니다.
     *
     * @param {Element|null} element - 검사할 DOM 요소
     * @returns {boolean} 최종 제출 버튼 또는 submit 타입이면 `true`, 아니면 `false`
     */
    function isFinalSubmitElement(element) {
        if (!element || element.nodeType !== 1) {
            return false;
        }

        // 공고 상세 페이지의 모달 열기 버튼 및 이력서 변경/선택완료 버튼은 절대 최종 제출 버튼으로 간주하지 않는다.
        if (
            typeof element.matches === 'function' &&
            element.matches(
                'button.sri_btn_lg, #btnLayerApply, [data-sentry-component="ApplyButton"], .btn-change, .dev-btn-change, .dev-btn-submit-change, .devBtnResumeEnd, .btn_apply_form_close, #btnResumeChange, [data-click-code-name="이력서선택완료_btn"]'
            )
        ) {
            return false;
        }
        const compactForCheck = normalizeCompactText(
            (element.textContent || '') + ' ' + (element.value || '')
        );
        if (
            compactForCheck === '선택완료' ||
            compactForCheck === '변경하기' ||
            compactForCheck === '이력서변경' ||
            compactForCheck === '미리보기'
        ) {
            return false;
        }
        const inlineOnclick = element.getAttribute ? element.getAttribute('onclick') || '' : '';
        if (
            inlineOnclick.includes('quickApplyForm') ||
            inlineOnclick.includes('goAIR') ||
            inlineOnclick.includes('openResumeList') ||
            inlineOnclick.includes('confirmResumeSelect')
        ) {
            return false;
        }

        if (
            typeof element.matches === 'function' &&
            element.matches(
                'div.wrap_global_apply div.area_btns button, div.page-footer button.dev-btn-apply, div.rquickbanner-btm-fix-btn button, [data-click-code-name="입사지원_btn"]'
            )
        ) {
            return true;
        }

        const domType = String(element.type || '').trim().toLowerCase();
        const attrType = String(
            element.getAttribute ? element.getAttribute('type') || '' : ''
        )
            .trim()
            .toLowerCase();
        if (domType === 'submit' || attrType === 'submit') {
            return true;
        }

        const labels = extractCompactLabels(element);
        for (let i = 0; i < labels.length; i += 1) {
            const label = labels[i];
            for (let j = 0; j < SUBMIT_LABEL_PATTERNS.length; j += 1) {
                const pattern = SUBMIT_LABEL_PATTERNS[j];
                if (label === pattern || label.includes(pattern)) {
                    return true;
                }
            }
        }
        return false;
    }

    /**
     * 요소가 이력서 선택 대상에서 제외해야 하는 제출 버튼 또는 보조 액션/닫기 컨트롤인지 판별합니다.
     *
     * @param {Element|null} element - 검사할 DOM 요소
     * @returns {boolean} 제외 대상 컨트롤이면 `true`, 아니면 `false`
     */
    function isExcludedActionElement(element) {
        if (!element || element.nodeType !== 1) {
            return true;
        }
        if (isFinalSubmitElement(element)) {
            return true;
        }
        const hrefAttr = element.getAttribute ? String(element.getAttribute('href') || '').toLowerCase() : '';
        const onclickAttr = element.getAttribute ? String(element.getAttribute('onclick') || '').toLowerCase() : '';
        const classAttr = element.className ? String(element.className).toLowerCase() : '';
        if (
            hrefAttr.includes('resumeview') ||
            hrefAttr.includes('preview') ||
            hrefAttr.includes('/edit') ||
            onclickAttr.includes('preview') ||
            onclickAttr.includes('resumeview') ||
            classAttr.includes('preview') ||
            classAttr.includes('btn_preview') ||
            classAttr.includes('resume_edit')
        ) {
            return true;
        }

        const labels = extractCompactLabels(element);
        for (let i = 0; i < labels.length; i += 1) {
            const label = labels[i];
            for (let j = 0; j < EXCLUDED_ACTION_PATTERNS.length; j += 1) {
                const pattern = EXCLUDED_ACTION_PATTERNS[j];
                if (label === pattern || (label.length <= 15 && label.includes(pattern))) {
                    return true;
                }
            }
        }
        return false;
    }

    /**
     * 화면 우측 상단에 이력서 자동 선택 완료를 알리는 미니 토스트를 중복 없이 표시합니다.
     *
     * @param {string} resumeTitle - 자동 선택된 이력서 제목 문자열
     * @returns {void}
     */
    function showToast(resumeTitle) {
        if (!resumeTitle || !String(resumeTitle).trim()) {
            return;
        }

        const parentRoot = document.body || document.documentElement;
        if (!parentRoot) {
            return;
        }

        if (toastTimerId !== null) {
            window.clearTimeout(toastTimerId);
            toastTimerId = null;
        }

        const existingToast = document.getElementById(TOAST_ELEMENT_ID);
        if (existingToast && existingToast.parentNode) {
            existingToast.parentNode.removeChild(existingToast);
        }

        const toast = document.createElement('div');
        toast.id = TOAST_ELEMENT_ID;
        toast.setAttribute('role', 'status');
        toast.setAttribute('aria-live', 'polite');
        toast.textContent =
            "[구직비서] '" + normalizeText(resumeTitle) + "' 이력서가 자동 선택되었습니다.";

        Object.assign(toast.style, {
            position: 'fixed',
            top: '20px',
            right: '20px',
            zIndex: '2147483647',
            maxWidth: '360px',
            padding: '12px 16px',
            borderRadius: '10px',
            backgroundColor: '#0f172a',
            color: '#f8fafc',
            border: '1px solid #10b981',
            boxShadow: '0 10px 25px rgba(15, 23, 42, 0.35)',
            fontSize: '13px',
            fontWeight: '600',
            lineHeight: '1.45',
            fontFamily:
                "-apple-system, BlinkMacSystemFont, 'Malgun Gothic', 'Apple SD Gothic Neo', sans-serif",
            pointerEvents: 'none',
            opacity: '0',
            transform: 'translateY(-6px)',
            transition: 'opacity 180ms ease, transform 180ms ease',
        });

        parentRoot.appendChild(toast);

        /**
         * 토스트 요소의 페이드 인 진입 애니메이션을 시작합니다.
         *
         * @returns {void}
         */
        function animateToastIn() {
            toast.style.opacity = '1';
            toast.style.transform = 'translateY(0)';
        }

        /**
         * 페이드 아웃 전환이 끝난 토스트 DOM 요소를 문서에서 제거합니다.
         *
         * @returns {void}
         */
        function removeToastElement() {
            if (toast.parentNode) {
                toast.parentNode.removeChild(toast);
            }
        }

        /**
         * 지정 시간 경과 후 토스트를 부드럽게 숨기고 DOM에서 제거합니다.
         *
         * @returns {void}
         */
        function dismissToastAfterDelay() {
            toast.style.opacity = '0';
            toast.style.transform = 'translateY(-6px)';
            window.setTimeout(removeToastElement, 220);
            toastTimerId = null;
        }

        window.requestAnimationFrame(animateToastIn);
        toastTimerId = window.setTimeout(dismissToastAfterDelay, TOAST_DURATION_MS);
    }

    /**
     * `<input type="radio">` 요소와 연결된 `<label>` 또는 단일 선택 텍스트를 찾아 반환합니다.
     *
     * @param {Element} container - 탐색 범위 컨테이너 요소
     * @param {HTMLInputElement} radio - 텍스트를 조회할 라디오 입력 요소
     * @returns {{ clickTarget: Element, labelElement: Element|null, text: string }} 연결 대상과 라벨 텍스트 정보
     */
    function resolveRadioLabelInfo(container, radio) {
        let labelElement = null;
        if (radio.id) {
            const escapedId =
                typeof CSS !== 'undefined' && typeof CSS.escape === 'function'
                    ? CSS.escape(radio.id)
                    : radio.id.replace(/"/g, '\\"');
            labelElement = container.querySelector('label[for="' + escapedId + '"]');
        }
        if (!labelElement && typeof radio.closest === 'function') {
            labelElement = radio.closest('label');
        }

        let resolvedText = labelElement ? normalizeText(labelElement.textContent) : '';
        if (!resolvedText) {
            resolvedText = normalizeText(
                radio.getAttribute('aria-label') ||
                    radio.getAttribute('data-title') ||
                    radio.getAttribute('title') ||
                    ''
            );
        }

        if (!resolvedText && typeof radio.closest === 'function') {
            const row = radio.closest('li, tr, dd, p, div');
            if (row && row.querySelectorAll('input[type="radio"]').length === 1) {
                resolvedText = normalizeText(row.textContent);
            }
        }

        const clickTarget =
            labelElement && isElementVisible(labelElement) ? labelElement : radio;

        return {
            clickTarget: clickTarget,
            labelElement: labelElement,
            text: resolvedText,
        };
    }

    /**
     * 주어진 요소 내부에 중첩된 상호작용/액션 자식 요소가 포함되어 있는지 검사합니다.
     *
     * @param {Element} element - 검사할 후보 DOM 요소
     * @returns {boolean} 중첩 상호작용 자식이 존재하면 `true`, 리프/단독 항목이면 `false`
     */
    function hasNestedInteractiveChild(element) {
        const tag = element.tagName ? element.tagName.toUpperCase() : '';
        const nested = element.querySelectorAll(
            'button, a, input, select, textarea, [role="button"], [role="option"], [role="radio"]'
        );
        if (nested.length === 0) {
            return false;
        }
        if (
            tag === 'LABEL' &&
            nested.length === 1 &&
            nested[0].tagName &&
            nested[0].tagName.toUpperCase() === 'INPUT' &&
            String(nested[0].type || '').toLowerCase() === 'radio'
        ) {
            return false;
        }
        return true;
    }

    /**
     * 텍스트가 목표 이력서 제목과 정확 일치 또는 부분 일치하는지 판정합니다.
     *
     * @param {string} candidateText - 후보 DOM 요소에서 추출한 텍스트
     * @param {string} normalizedTarget - 공백 정규화된 목표 이력서 제목
     * @param {string} compactTarget - 모든 공백이 제거된 목표 이력서 제목
     * @returns {'exact'|'partial'|null} 일치 등급 (`'exact'`, `'partial'`, 또는 불일치 시 `null`)
     */
    function matchResumeText(candidateText, normalizedTarget, compactTarget) {
        const normalizedCandidate = normalizeText(candidateText);
        const compactCandidate = normalizeCompactText(candidateText);
        if (!normalizedCandidate || !compactCandidate) {
            return null;
        }
        if (normalizedCandidate === normalizedTarget || compactCandidate === compactTarget) {
            return 'exact';
        }
        if (
            normalizedCandidate.includes(normalizedTarget) ||
            compactCandidate.includes(compactTarget)
        ) {
            return 'partial';
        }
        return null;
    }

    /**
     * 현재 요소의 직계 자식 중에 동일한 목표 이력서 제목을 갖는 더 구체적인 표시 요소가 있는지 확인합니다.
     *
     * @param {Element} item - 상위 후보 요소
     * @param {string} normalizedTarget - 공백 정규화된 목표 이력서 제목
     * @param {string} compactTarget - 모든 공백이 제거된 목표 이력서 제목
     * @returns {boolean} 더 구체적인 매칭 자식 요소가 존재하면 `true`
     */
    function hasMatchingVisibleChild(item, normalizedTarget, compactTarget) {
        const children = item.children || [];
        for (let i = 0; i < children.length; i += 1) {
            const child = children[i];
            if (
                isElementVisible(child) &&
                !isExcludedActionElement(child) &&
                matchResumeText(child.textContent, normalizedTarget, compactTarget) !== null
            ) {
                return true;
            }
        }
        return false;
    }

    /**
     * 후보 요소에 대해 안전 가드레일을 재검증한 뒤 이력서 선택 상태만 활성화합니다.
     *
     * - 목적: 어떠한 경우에도 `isFinalSubmitElement` 또는 `isExcludedActionElement` 대상에
     *   `.click()`을 호출하지 않도록 호출 직전 최종 방어선을 제공합니다.
     *
     * @param {Element|null} target - 클릭 또는 체크할 이력서 항목 요소
     * @param {HTMLInputElement|null} radio - 연관된 라디오 입력 요소(없으면 `null`)
     * @returns {boolean} 선택 활성화 수행 성공 여부
     */
    function activateSafeResumeTarget(target, radio) {
        if (radio) {
            if (isFinalSubmitElement(radio) || isExcludedActionElement(radio)) {
                return false;
            }
            if (target && (isFinalSubmitElement(target) || isExcludedActionElement(target))) {
                return false;
            }
            if (!radio.checked) {
                if (target && target !== radio && isElementVisible(target)) {
                    target.click();
                } else if (isElementVisible(radio)) {
                    radio.click();
                }
                if (!radio.checked) {
                    radio.checked = true;
                }
                radio.dispatchEvent(new Event('input', { bubbles: true }));
                radio.dispatchEvent(new Event('change', { bubbles: true }));
            }
            return true;
        }

        if (!target || isFinalSubmitElement(target) || isExcludedActionElement(target)) {
            return false;
        }
        target.click();
        target.dispatchEvent(new Event('change', { bubbles: true }));
        return true;
    }

    /**
     * 입사지원 컨테이너 내부에서 목표 이력서 제목(`targetResumeTitle`)에 해당하는 항목을 탐색해 자동 선택합니다.
     *
     * - 목적: `<select>` 드롭다운을 우선 확인하고, 이어서 `<input type="radio">` + `<label>` 및
     *   리프 이력서 목록 항목을 정확 일치(`===`) 우선·부분 일치(`includes`) 차순으로 선택합니다.
     * - 가드레일: `targetResumeTitle`이 `null`/공백이면 아무 항목도 선택하지 않고 `false`를 반환하며,
     *   최종 제출 버튼 및 제외 액션 요소는 절대 클릭하지 않습니다.
     *
     * @param {Element|null} container - 입사지원 모달/바텀시트/레이어 컨테이너 요소
     * @param {string|null|undefined} targetResumeTitle - 자동 선택할 목표 이력서 제목
     * @returns {boolean} 목표 이력서를 찾아 선택했으면 `true`, 아니면 `false`
     */
    function selectResumeInContainer(container, targetResumeTitle) {
        if (!container || !targetResumeTitle || !String(targetResumeTitle).trim()) {
            return false;
        }

        const normalizedTarget = normalizeText(targetResumeTitle);
        const compactTarget = normalizeCompactText(targetResumeTitle);

        // 1단계: <select> 드롭다운의 <option> 우선 탐색 (정확 일치 우선 -> 부분 일치 폴백)
        const selectElements = container.querySelectorAll('select');
        let bestPartialSelect = null;

        for (let i = 0; i < selectElements.length; i += 1) {
            const selectEl = selectElements[i];
            if (selectEl.disabled) {
                continue;
            }
            const options = selectEl.options || [];
            for (let j = 0; j < options.length; j += 1) {
                const opt = options[j];
                if (opt.disabled) {
                    continue;
                }
                const matchKind = matchResumeText(
                    opt.textContent,
                    normalizedTarget,
                    compactTarget
                );
                if (matchKind === 'exact') {
                    opt.selected = true;
                    selectEl.value = opt.value;
                    selectEl.dispatchEvent(new Event('change', { bubbles: true }));
                    selectEl.dispatchEvent(new Event('input', { bubbles: true }));
                    return true;
                }
                if (matchKind === 'partial' && !bestPartialSelect) {
                    bestPartialSelect = { selectEl: selectEl, optionEl: opt };
                }
            }
        }

        if (bestPartialSelect) {
            bestPartialSelect.optionEl.selected = true;
            bestPartialSelect.selectEl.value = bestPartialSelect.optionEl.value;
            bestPartialSelect.selectEl.dispatchEvent(new Event('change', { bubbles: true }));
            bestPartialSelect.selectEl.dispatchEvent(new Event('input', { bubbles: true }));
            return true;
        }

        // 2단계: <input type="radio"> + <label> 후보 탐색
        const exactCandidates = [];
        const partialCandidates = [];
        const radioElements = container.querySelectorAll('input[type="radio"]');

        for (let i = 0; i < radioElements.length; i += 1) {
            const radio = radioElements[i];
            if (radio.disabled) {
                continue;
            }
            const info = resolveRadioLabelInfo(container, radio);
            if (!isElementVisible(info.clickTarget) && !isElementVisible(radio)) {
                continue;
            }
            if (
                isExcludedActionElement(radio) ||
                (info.labelElement && isExcludedActionElement(info.labelElement))
            ) {
                continue;
            }

            const matchKind = matchResumeText(info.text, normalizedTarget, compactTarget);
            if (matchKind === 'exact') {
                exactCandidates.push({ target: info.clickTarget, radio: radio });
            } else if (matchKind === 'partial') {
                partialCandidates.push({ target: info.clickTarget, radio: radio });
            }
        }

        if (exactCandidates.length > 0) {
            return activateSafeResumeTarget(exactCandidates[0].target, exactCandidates[0].radio);
        }

        // 3단계: 리프/이력서 목록 항목 컨트롤 탐색 (제출/액션 버튼 및 중첩 컨테이너 배제)
        const itemSelectors = 'label, li, tr, a, button, span, div';
        const itemElements = container.querySelectorAll(itemSelectors);

        for (let i = 0; i < itemElements.length; i += 1) {
            const item = itemElements[i];
            if (!isElementVisible(item) || isExcludedActionElement(item)) {
                continue;
            }
            if (hasNestedInteractiveChild(item)) {
                continue;
            }

            const matchKind = matchResumeText(item.textContent, normalizedTarget, compactTarget);
            if (!matchKind) {
                continue;
            }

            if (hasMatchingVisibleChild(item, normalizedTarget, compactTarget)) {
                continue;
            }

            if (matchKind === 'exact') {
                exactCandidates.push({ target: item, radio: null });
            } else {
                partialCandidates.push({ target: item, radio: null });
            }
        }

        if (exactCandidates.length > 0) {
            return activateSafeResumeTarget(exactCandidates[0].target, exactCandidates[0].radio);
        }
        if (partialCandidates.length > 0) {
            return activateSafeResumeTarget(partialCandidates[0].target, partialCandidates[0].radio);
        }

        return false;
    }

    /**
     * 사용자가 신뢰 가능한(trusted) 방식으로 최종 지원 제출 버튼 또는 폼을 제출했을 때 완료 통지를 전송합니다.
     *
     * @param {Event} event - DOM `click` 또는 `submit` 이벤트 객체
     * @returns {void}
     */
    function handleTrustedSubmitEvent(event) {
        if (!event || event.isTrusted !== true) {
            return;
        }
        if (!currentSession) {
            return;
        }
        notifyApplyCompleted(currentSession);
    }

    /**
     * 입사지원 컨테이너 내부의 최종 제출 버튼 및 `<form>`에 사용자 직접 클릭/제출 감지 리스너를 부착합니다.
     *
     * - 목적: 스크립트는 절대 제출 버튼을 자동 클릭하지 않으며,
     *   사용자의 실제 클릭(`event.isTrusted === true`) 발생 시에만 `POST /api/applied`를 호출합니다.
     *
     * @param {Element|null} root - 제출 버튼 및 폼을 탐색할 루트 DOM 요소
     * @param {object} session - 활성 공고 세션 객체
     * @returns {void}
     */
    function attachSubmitListeners(root, session) {
        if (!root || !session) {
            return;
        }
        currentSession = session;

        const submitCandidates = root.querySelectorAll(
            'button, input[type="submit"], input[type="button"], a, span[role="button"]'
        );
        for (let i = 0; i < submitCandidates.length; i += 1) {
            const btn = submitCandidates[i];
            if (!isFinalSubmitElement(btn) || observedSubmitElements.has(btn)) {
                continue;
            }
            observedSubmitElements.add(btn);
            btn.addEventListener('click', handleTrustedSubmitEvent, true);
        }

        const forms = root.querySelectorAll('form');
        for (let i = 0; i < forms.length; i += 1) {
            const form = forms[i];
            if (observedForms.has(form)) {
                continue;
            }
            observedForms.add(form);
            form.addEventListener('submit', handleTrustedSubmitEvent, true);
        }
    }

    /**
     * 후보 컨테이너가 실제 입사지원 모달/레이어(이력서 선택지 또는 폼 포함)인지 판별합니다.
     *
     * - 목적: 공고 상세 페이지의 단순 `[입사지원]` 열기 버튼 래퍼를 입사지원 창으로 오인하여
     *   조기 제출 통지가 발생하는 것을 방지합니다.
     *
     * @param {Element} container - 가시성이 확인된 후보 컨테이너 요소
     * @returns {boolean} 유효한 입사지원 창 컨테이너이면 `true`
     */
    function isApplyFormContainer(container) {
        if (!container) {
            return false;
        }
        if (
            container.matches(
                'div.wrap_global_apply, div.wrap_layer_apply, div.layer_apply, #apply_layer, .layer_pop_apply, div.rquickbanner-container, #applyLayerMainApplyInfo, div.apply-page, .popup_apply, .modal_apply, div[role="dialog"], div[class*="layer_apply"]'
            )
        ) {
            return true;
        }
        return Boolean(
            container.querySelector('select, input[type="radio"], form, [class*="resume"], [id*="resume"]')
        );
    }

    /**
     * 사람인 및 인크루트의 입사지원 바텀시트/레이어 DOM 변이를 감지해 이력서 자동 선택과 제출 감지를 수행합니다.
     *
     * @param {object} session - 활성 공고 세션 객체
     * @param {string} platform - `'SARAMIN'` 또는 `'INCRUIT'` 플랫폼 식별자
     * @returns {void}
     */
    function handleSaraminOrIncruitMutation(session, platform) {
        const isDedicatedApplyContext =
            window !== window.top ||
            Boolean(window.opener) ||
            /apply|onpass|support|jobpost_apply/i.test(window.location.href);
        const selector =
            platform === 'SARAMIN'
                ? 'div.wrap_global_apply, div.wrap_layer_apply, div.layer_apply, #apply_layer, .layer_pop_apply'
                : 'div.rquickbanner-container, #applyLayerMainApplyInfo, div[class*="layer"], div[id*="apply"], div[class*="apply"], div[class*="resume"], ul[class*="resume"], .popup_apply, .modal_apply, div[role="dialog"], form[name*="apply"]';

        const matched = document.querySelectorAll(selector);
        const containers = [];
        for (let i = 0; i < matched.length; i += 1) {
            const el = matched[i];
            if (isElementVisible(el) && (isDedicatedApplyContext || isApplyFormContainer(el))) {
                containers.push(el);
            }
        }

        if (containers.length === 0 && isDedicatedApplyContext && document.body) {
            containers.push(document.body);
        }

        for (let i = 0; i < containers.length; i += 1) {
            const container = containers[i];

            if (platform === 'SARAMIN' && !saraminResumeTypeClicked && !resumeSelected) {
                const hasResumeChoice = Boolean(
                    container.querySelector('input[type="radio"], [class*="resume"], [id*="resume"]')
                );
                if (!hasResumeChoice) {
                    const typeButtons = container.querySelectorAll('button');
                    for (let j = 0; j < typeButtons.length; j += 1) {
                        const btn = typeButtons[j];
                        if (!isElementVisible(btn)) {
                            continue;
                        }
                        const compact = normalizeCompactText(btn.textContent || '');
                        if (compact.includes('사람인이력서로지원')) {
                            saraminResumeTypeClicked = true;
                            btn.click();
                            break;
                        }
                    }
                }
            }

            if (platform === 'INCRUIT') {
                const currentResumeEl = container.querySelector('#applyLayerIncFormView .rc-txt-ellipsis');
                const currentTitle = currentResumeEl ? normalizeText(currentResumeEl.textContent || '') : '';
                const targetTitle = session.target_resume_title ? normalizeText(session.target_resume_title) : '';

                if (!resumeSelected) {
                    if (targetTitle && currentTitle && (currentTitle === targetTitle || currentTitle.includes(targetTitle))) {
                        resumeSelected = true;
                        showToast(session.target_resume_title);
                    } else if (targetTitle) {
                        // #btnResumeChange 클릭 후 열리는 div.c-up-layer-in 이력서 변경 모달 우선 탐색
                        const upLayer = document.querySelector('div.c-up-layer-in');
                        if (upLayer) {
                            if (!isElementVisible(upLayer)) {
                                // 모달이 DOM에 막 추가되어 애니메이션 중이면 재클릭하지 않고 다음 변이를 기다린다.
                                return;
                            }
                            const normalizedTarget = normalizeText(targetTitle);
                            const compactTarget = normalizeCompactText(targetTitle);
                            const boxes = upLayer.querySelectorAll('.rquickbanner-form-box');
                            let matchedBox = false;

                            for (let b = 0; b < boxes.length; b += 1) {
                                const box = boxes[b];
                                const titleEl = box.querySelector('.rc-txt-ellipsis');
                                const candidate = titleEl ? titleEl.textContent || '' : '';
                                if (!matchResumeText(candidate, normalizedTarget, compactTarget)) {
                                    continue;
                                }

                                const radio = box.querySelector('input[type="radio"]');
                                const labelEl = box.querySelector('label[for], label.rc-radio');
                                if (labelEl) {
                                    labelEl.click();
                                }
                                if (radio) {
                                    radio.checked = true;
                                    radio.dispatchEvent(new Event('input', { bubbles: true }));
                                    radio.dispatchEvent(new Event('change', { bubbles: true }));
                                }

                                const confirmBtn = upLayer.querySelector(
                                    'button[data-click-code-name="이력서선택완료_btn"], .rquickbanner-btm-fix-btn button'
                                );
                                if (confirmBtn && isElementVisible(confirmBtn)) {
                                    confirmBtn.click();
                                }

                                matchedBox = true;
                                resumeSelected = true;
                                showToast(session.target_resume_title);
                                break;
                            }

                            if (!matchedBox) {
                                console.info('[구직비서][INCRUIT] c-up-layer-in에서 일치하는 이력서 미발견:', {
                                    boxCount: boxes.length,
                                    targetTitle,
                                });
                            }
                        } else if (incruitChangeAttempts < 6) {
                            const now = Date.now();
                            if (now - lastIncruitClickAt < 1200) {
                                // MutationObserver 연타로 모달이 열리기 전에 재클릭되는 것을 방지한다.
                                return;
                            }
                            const changeBtn = container.querySelector('#btnResumeChange');
                            if (changeBtn && isElementVisible(changeBtn)) {
                                incruitChangeAttempts += 1;
                                lastIncruitClickAt = now;
                                console.info('[구직비서][INCRUIT] 이력서 변경 클릭 시도:', incruitChangeAttempts, {
                                    currentTitle,
                                    targetTitle,
                                });
                                changeBtn.click();
                                setTimeout(function retryIncruit() {
                                    if (!resumeSelected && currentSession) {
                                        dispatchPlatformHandler(currentSession);
                                    }
                                }, 1300);
                            }
                        }
                    }
                }
            } else if (!resumeSelected) {
                const selected = selectResumeInContainer(container, session.target_resume_title);
                if (selected) {
                    resumeSelected = true;
                    showToast(session.target_resume_title);
                }
            }

            // 사람인은 모달 하단 제출 영역(.area_btns), 인크루트는 .rquickbanner-btm-fix-btn만 감시 (이력서 변경/선택완료 오인 방지)
            const submitScope =
                platform === 'SARAMIN'
                    ? container.querySelector('.area_btns')
                    : container.querySelector('.rquickbanner-btm-fix-btn');
            if (submitScope) {
                attachSubmitListeners(submitScope, session);
            }
        }
    }

    /**
     * 잡코리아 입사지원 팝업/모달(`div.apply-page`, `/Recruit/OnPass`)을 감지하고 필요 시 `[변경]` 클릭 ➔ 이력서 선택 ➔ `[변경하기]`를 수행합니다.
     *
     * @param {object} session - 활성 공고 세션 객체
     * @returns {void}
     */
    function handleJobKoreaMutation(session) {
        const isDedicatedApplyPage =
            window !== window.top ||
            Boolean(window.opener) ||
            /apply|onpass|support/i.test(window.location.href);
        const modalSelector =
            'div.apply-page, div[class*="apply"], div[id*="apply"], div[class*="layer_apply"], div[class*="modal"], div[class*="popup"], div[role="dialog"], .popup_apply, section[class*="apply"], form[class*="apply"]';
        const matched = document.querySelectorAll(modalSelector);
        const containers = [];

        for (let i = 0; i < matched.length; i += 1) {
            const el = matched[i];
            if (isElementVisible(el) && (isDedicatedApplyPage || isApplyFormContainer(el))) {
                containers.push(el);
            }
        }

        if (isDedicatedApplyPage && document.body && containers.indexOf(document.body) === -1) {
            containers.push(document.body);
        }

        if (containers.length === 0) {
            return;
        }

        const targetTitleRaw = session.target_resume_title ? String(session.target_resume_title).trim() : '';
        const hasTargetTitle = Boolean(targetTitleRaw);

        for (let i = 0; i < containers.length; i += 1) {
            const container = containers[i];
            const resumeSection = container.querySelector('.dev-jobkorea-resume') || container;

            // 1단계: 현재 선택된 이력서 제목이 목표와 이미 일치하면 바로 완료 처리
            if (!resumeSelected && hasTargetTitle) {
                const currentResumeEl = resumeSection.querySelector('.section-content .resume-name');
                if (
                    currentResumeEl &&
                    matchResumeText(
                        currentResumeEl.textContent || '',
                        normalizeText(targetTitleRaw),
                        normalizeCompactText(targetTitleRaw)
                    )
                ) {
                    resumeSelected = true;
                    showToast(targetTitleRaw);
                }
            }

            // 2단계: 다른 이력서가 선택되어 있으면 [변경] 버튼 클릭 후 목록에서 선택하고 [변경하기] 클릭
            if (!resumeSelected && hasTargetTitle) {
                const optionWrapper = resumeSection.querySelector('.option-wrapper');
                const isOptionOpen = optionWrapper ? isElementVisible(optionWrapper) : false;

                if (!isOptionOpen && jobkoreaExpandAttempts < 6) {
                    const changeBtn =
                        resumeSection.querySelector('button.dev-jobkorea-resume-change, button.dev-btn-change') ||
                        null;
                    if (changeBtn && isElementVisible(changeBtn)) {
                        jobkoreaExpandAttempts += 1;
                        console.info('[구직비서][JOBKOREA] 변경 버튼 클릭 시도:', jobkoreaExpandAttempts);
                        changeBtn.click();
                        attachSubmitListeners(container.querySelector('.page-footer') || container, session);
                        setTimeout(function retryJobKoreaExpand() {
                            if (!resumeSelected && currentSession) {
                                dispatchPlatformHandler(currentSession);
                            }
                        }, 350);
                        return;
                    }
                }

                if (isOptionOpen && optionWrapper) {
                    const normalizedTarget = normalizeText(targetTitleRaw);
                    const compactTarget = normalizeCompactText(targetTitleRaw);
                    const radios = optionWrapper.querySelectorAll('input[name="R_No_radio"], input[type="radio"]');
                    let matchedRadio = null;

                    for (let r = 0; r < radios.length; r += 1) {
                        const radio = radios[r];
                        const dataTitle = radio.getAttribute('data-title') || '';
                        const labelInfo = resolveRadioLabelInfo(optionWrapper, radio);
                        const candidate = dataTitle || labelInfo.text;
                        if (matchResumeText(candidate, normalizedTarget, compactTarget)) {
                            matchedRadio = { radio, labelEl: labelInfo.labelEl };
                            break;
                        }
                    }

                    console.info('[구직비서][JOBKOREA] 이력서 옵션 탐색:', {
                        radioCount: radios.length,
                        matched: Boolean(matchedRadio),
                        targetTitleRaw,
                    });

                    if (matchedRadio) {
                        activateSafeResumeTarget(matchedRadio.labelEl || matchedRadio.radio, matchedRadio.radio);
                        const applyChangeBtn = optionWrapper.querySelector('.dev-btn-submit-change, .btn-submit-change');
                        if (applyChangeBtn && isElementVisible(applyChangeBtn)) {
                            applyChangeBtn.click();
                        }
                        resumeSelected = true;
                        showToast(targetTitleRaw);
                    }
                }
            }

            if (!resumeSelected) {
                const selected = selectResumeInContainer(container, session.target_resume_title);
                if (selected) {
                    resumeSelected = true;
                    showToast(session.target_resume_title);
                }
            }
            attachSubmitListeners(container.querySelector('.page-footer') || container, session);
        }
    }

    /**
     * 공고 상세 페이지 진입 시 플랫폼별 `[입사지원]`/`[즉시 지원]`/`[바로지원]` 열기 버튼을 1회 자동 클릭합니다.
     *
     * @param {string} platform - 현재 플랫폼 (`'SARAMIN'`, `'JOBKOREA'`, `'INCRUIT'`)
     * @returns {void}
     */
    function tryAutoOpenApplyModal(platform) {
        if (applyOpenerClicked || resumeSelected) {
            return;
        }
        const pathname = window.location.pathname || '';
        if (
            document.querySelector('div.wrap_global_apply, div.apply-page, div.rquickbanner-container') ||
            /\/(OnPass|apply|jobpost_apply)/i.test(pathname) ||
            /^apply\./i.test(window.location.hostname)
        ) {
            applyOpenerClicked = true;
            return;
        }

        let openerBtn = null;
        if (platform === 'SARAMIN') {
            openerBtn = document.querySelector(
                'button.sri_btn_lg[onclick*="quickApplyForm"], button.for_btn_event[onclick*="quickApplyForm"]'
            );
        } else if (platform === 'JOBKOREA') {
            openerBtn = document.querySelector('button[data-sentry-component="ApplyButton"]');
        } else if (platform === 'INCRUIT') {
            openerBtn = document.querySelector('#btnLayerApply');
        }

        if (openerBtn && isElementVisible(openerBtn)) {
            const openerCompact = normalizeCompactText(openerBtn.textContent || '');
            if (openerCompact.includes('홈페이지')) {
                applyOpenerClicked = true;
                console.info('[구직비서] 홈페이지 지원 공고이므로 자동 클릭을 건너뜁니다:', platform);
                return;
            }
            if (platform === 'JOBKOREA' && !openerCompact.includes('즉시지원')) {
                applyOpenerClicked = true;
                console.info('[구직비서] 즉시 지원 버튼이 아니므로 자동 클릭을 건너뜁니다:', openerCompact);
                return;
            }
            applyOpenerClicked = true;
            console.info('[구직비서] 지원 모달 열기 버튼 자동 클릭:', platform);
            openerBtn.click();
        }
    }

    /**
     * 현재 활성 플랫폼에 맞는 DOM 핸들러를 호출합니다.
     *
     * @param {object} session - 활성 공고 세션 객체
     * @returns {void}
     */
    function dispatchPlatformHandler(session) {
        const platform = detectCurrentPlatform(window.location.hostname);
        if (!platform) {
            return;
        }
        tryAutoOpenApplyModal(platform);
        if (platform === 'SARAMIN' || platform === 'INCRUIT') {
            handleSaraminOrIncruitMutation(session, platform);
        } else if (platform === 'JOBKOREA') {
            handleJobKoreaMutation(session);
        }
    }

    /**
     * `MutationObserver`에서 전달된 변경 목록 중 자체 토스트 변경만 있는지 판별합니다.
     *
     * @param {MutationRecord[]} mutations - DOM 변이 레코드 배열
     * @returns {boolean} 스크립트 자체 토스트 외의 실제 페이지 DOM 변경이 있으면 `true`
     */
    function hasRelevantDomMutations(mutations) {
        for (let i = 0; i < mutations.length; i += 1) {
            const target = mutations[i].target;
            if (!target) {
                continue;
            }
            if (target.id === TOAST_ELEMENT_ID) {
                continue;
            }
            if (typeof target.closest === 'function' && target.closest('#' + TOAST_ELEMENT_ID)) {
                continue;
            }
            return true;
        }
        return false;
    }

    /**
     * 페이지 내 DOM 변경을 감시하는 `MutationObserver`를 시작하고 초기 스캔을 즉시 수행합니다.
     *
     * @param {object} session - 현재 URL과 매칭된 활성 공고 세션 객체
     * @returns {void}
     */
    function startDomObserver(session) {
        if (activeDomObserver) {
            activeDomObserver.disconnect();
            activeDomObserver = null;
        }

        const observeRoot = document.body || document.documentElement;
        if (!observeRoot) {
            return;
        }

        dispatchPlatformHandler(session);

        /**
         * DOM 변이 콜백을 받아 URL 전환 여부를 확인하고 플랫폼 핸들러를 재실행합니다.
         *
         * @param {MutationRecord[]} mutations - 발생한 DOM 변이 목록
         * @returns {void}
         */
        function handleDomMutations(mutations) {
            if (window.location.href !== lastObservedHref) {
                handleLocationChange();
                return;
            }
            if (!hasRelevantDomMutations(mutations)) {
                return;
            }
            dispatchPlatformHandler(session);
        }

        activeDomObserver = new MutationObserver(handleDomMutations);
        activeDomObserver.observe(observeRoot, {
            childList: true,
            subtree: true,
            attributes: true,
        });
    }

    /**
     * 페이지 이동 또는 SPA 라우트 전환 시 이전 옵저버를 정리하고 페이지별 상태 플래그를 초기화합니다.
     *
     * @returns {void}
     */
    function resetAssistantState() {
        initGeneration += 1;
        if (activeDomObserver) {
            activeDomObserver.disconnect();
            activeDomObserver = null;
        }
        resumeSelected = false;
        applyReported = false;
        jobkoreaExpandAttempts = 0;
        incruitChangeAttempts = 0;
        lastIncruitClickAt = 0;
        applyOpenerClicked = false;
        saraminResumeTypeClicked = false;
        currentSession = null;

        const existingToast = document.getElementById(TOAST_ELEMENT_ID);
        if (existingToast && existingToast.parentNode) {
            existingToast.parentNode.removeChild(existingToast);
        }
    }

    /**
     * 브라우저 URL 변경이 감지되면 상태를 초기화하고 구직 비서 스크립트를 재초기화합니다.
     *
     * @returns {void}
     */
    function handleLocationChange() {
        const nextHref = window.location.href;
        if (nextHref === lastObservedHref) {
            return;
        }
        lastObservedHref = nextHref;
        resetAssistantState();
        initAssistant();
    }

    /**
     * `popstate`, `hashchange` 및 SPA 히스토리 전환을 감지하여 재초기화를 트리거하는 감시자를 등록합니다.
     *
     * @returns {void}
     */
    function registerNavigationWatchers() {
        if (navigationWatchersRegistered) {
            return;
        }
        navigationWatchersRegistered = true;

        window.addEventListener('popstate', handleLocationChange);
        window.addEventListener('hashchange', handleLocationChange);

        try {
            const originalPushState = window.history.pushState;
            const originalReplaceState = window.history.replaceState;

            if (typeof originalPushState === 'function') {
                /**
                 * SPA `history.pushState` 호출 시 URL 변경을 감지해 상태를 재초기화합니다.
                 *
                 * @returns {*} 원본 `pushState` 반환값
                 */
                window.history.pushState = function wrappedPushState() {
                    const result = originalPushState.apply(this, arguments);
                    handleLocationChange();
                    return result;
                };
            }
            if (typeof originalReplaceState === 'function') {
                /**
                 * SPA `history.replaceState` 호출 시 URL 변경을 감지해 상태를 재초기화합니다.
                 *
                 * @returns {*} 원본 `replaceState` 반환값
                 */
                window.history.replaceState = function wrappedReplaceState() {
                    const result = originalReplaceState.apply(this, arguments);
                    handleLocationChange();
                    return result;
                };
            }
        } catch (historyErr) {
            console.warn('[구직비서] 히스토리 내비게이션 래핑 생략:', historyErr);
        }
    }

    /**
     * `document-idle` 시점 또는 URL 전환 시 실행되어 활성 공고 세션을 조회하고 DOM 감시를 시작합니다.
     *
     * @returns {Promise<void>} 비동기 초기화 완료 Promise
     */
    async function initAssistant() {
        registerNavigationWatchers();
        const myGeneration = ++initGeneration;

        const session = await fetchActiveJobSession();
        if (myGeneration !== initGeneration) {
            return;
        }
        const matched = isMatchingActiveJob(session, window.location.href, document.referrer);
        console.info('[구직비서] 세션 조회 완료:', {
            hasActiveJob: Boolean(session && session.has_active_job),
            platform: session ? session.platform : null,
            externalId: session ? session.external_id : null,
            targetResume: session ? session.target_resume_title : null,
            matched,
            href: window.location.href,
        });
        if (!matched) {
            currentSession = null;
            return;
        }

        currentSession = session;
        startDomObserver(session);
    }

    initAssistant();
})();
