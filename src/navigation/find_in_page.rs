// Nexora Native-Grade Find in Page Component
// Clean floating search toolbar with non-destructive highlighting, match count, and keyboard navigation.

pub struct FindInPage;

impl FindInPage {
    /// Generates the injected JavaScript that creates or focuses the floating find bar.
    pub fn script_open() -> &'static str {
        r#"(function() {
    const BAR_ID = '__nexora_find_bar__';
    let existing = document.getElementById(BAR_ID);
    if (existing) {
        existing.style.display = 'flex';
        const input = existing.querySelector('input');
        if (input) {
            input.focus();
            input.select();
        }
        return;
    }

    const bar = document.createElement('div');
    bar.id = BAR_ID;
    bar.style.cssText = `
        position: fixed;
        top: 12px;
        right: 24px;
        z-index: 2147483647;
        display: flex;
        align-items: center;
        gap: 4px;
        background: #19191B;
        border: 1px solid rgba(237, 237, 237, 0.12);
        border-radius: 8px;
        padding: 4px 8px;
        box-shadow: 0 8px 24px rgba(0,0,0,0.45);
        font-family: "Segoe UI Variable Text", "Segoe UI", "Inter", -apple-system, BlinkMacSystemFont, sans-serif;
        font-size: 13px;
        color: #EDEDED;
        user-select: none;
    `;

    // Search Icon (Lucide Search SVG)
    const iconSpan = document.createElement('span');
    iconSpan.style.cssText = 'display:flex;align-items:center;color:#85858B;margin-left:4px;';
    iconSpan.innerHTML = `<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>`;

    // Input Field
    const input = document.createElement('input');
    input.type = 'text';
    input.placeholder = 'Find';
    input.style.cssText = `
        background: transparent;
        border: none;
        outline: none;
        color: #EDEDED;
        font-size: 13px;
        font-family: inherit;
        width: 192px;
        height: 28px;
        padding: 0 4px;
    `;

    // Match Counter
    const counter = document.createElement('span');
    counter.style.cssText = 'color:#A1A1A6;font-family:"JetBrains Mono","Cascadia Code",Consolas,monospace;font-variant-numeric:tabular-nums;font-size:12px;min-width:36px;text-align:center;padding:0 4px;';
    counter.textContent = '0/0';

    // Button style helper
    const btnStyle = `
        background: transparent;
        border: none;
        outline: none;
        color: #A1A1A6;
        cursor: pointer;
        width: 28px;
        height: 28px;
        padding: 0;
        border-radius: 6px;
        display: flex;
        align-items: center;
        justify-content: center;
        transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1), color 150ms cubic-bezier(0.22, 1, 0.36, 1);
    `;

    // Prev Button (ChevronUp)
    const prevBtn = document.createElement('button');
    prevBtn.style.cssText = btnStyle;
    prevBtn.title = 'Previous match (Shift+Enter)';
    prevBtn.innerHTML = `<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"/></svg>`;

    // Next Button (ChevronDown)
    const nextBtn = document.createElement('button');
    nextBtn.style.cssText = btnStyle;
    nextBtn.title = 'Next match (Enter)';
    nextBtn.innerHTML = `<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>`;

    // Close Button (X)
    const closeBtn = document.createElement('button');
    closeBtn.style.cssText = btnStyle;
    closeBtn.title = 'Close (Escape)';
    closeBtn.innerHTML = `<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>`;

    [prevBtn, nextBtn, closeBtn].forEach(btn => {
        btn.onmouseenter = () => { btn.style.backgroundColor = '#232325'; btn.style.color = '#EDEDED'; };
        btn.onmouseleave = () => { btn.style.backgroundColor = 'transparent'; btn.style.color = '#A1A1A6'; };
    });

    let currentIdx = 0;
    let totalMatches = 0;

    function countMatches(query) {
        if (!query) return 0;
        try {
            const escaped = query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
            const regex = new RegExp(escaped, 'gi');
            const text = document.body.innerText || '';
            const matches = text.match(regex);
            return matches ? matches.length : 0;
        } catch(e) {
            return 0;
        }
    }

    function search(forward) {
        const q = input.value;
        if (!q) {
            currentIdx = 0;
            totalMatches = 0;
            counter.textContent = '0/0';
            return;
        }

        totalMatches = countMatches(q);
        const found = window.find(q, false, !forward, true, false, false, false);
        if (found) {
            if (forward) {
                currentIdx = currentIdx >= totalMatches ? 1 : currentIdx + 1;
            } else {
                currentIdx = currentIdx <= 1 ? totalMatches : currentIdx - 1;
            }
        } else {
            currentIdx = 0;
        }

        counter.textContent = totalMatches > 0 ? `${currentIdx || 1}/${totalMatches}` : '0/0';
    }

    input.addEventListener('input', () => {
        currentIdx = 0;
        if (!input.value) {
            counter.textContent = '0/0';
            try { window.getSelection().removeAllRanges(); } catch(e) {}
            return;
        }
        search(true);
    });

    input.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') {
            e.preventDefault();
            search(!e.shiftKey);
        } else if (e.key === 'Escape') {
            e.preventDefault();
            closeBar();
        }
    });

    prevBtn.onclick = () => search(false);
    nextBtn.onclick = () => search(true);

    function closeBar() {
        bar.style.display = 'none';
        try { window.getSelection().removeAllRanges(); } catch(e) {}
    }

    closeBtn.onclick = closeBar;

    bar.appendChild(iconSpan);
    bar.appendChild(input);
    bar.appendChild(counter);
    bar.appendChild(prevBtn);
    bar.appendChild(nextBtn);
    bar.appendChild(closeBtn);

    document.documentElement.appendChild(bar);
    input.focus();
})();"#
    }
}

