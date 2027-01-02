use cef::{CefString, Frame, ImplFrame};

const WEBSTORE_BRANDING_SCRIPT: &str = r#"(() => {
  if (window.__vetraCwsPatched) return;
  window.__vetraCwsPatched = true;

  const REPLACEMENTS = [
    ['Add to Chrome', 'Add to Vetra'],
    ['Remove from Chrome', 'Remove from Vetra'],
    ['Добавить в Chrome', 'Добавить в Vetra'],
    ['Удалить из Chrome', 'Удалить из Vetra'],
  ];

  const rewriteText = (value) => {
    if (!value || value.indexOf('Chrome') === -1) return value;
    let out = value;
    for (const [from, to] of REPLACEMENTS) {
      if (out.indexOf(from) !== -1) {
        out = out.split(from).join(to);
      }
    }
    return out;
  };

  const hideSwitchBanner = () => {
    const candidates = document.querySelectorAll('a, button, [role="button"]');
    for (const el of candidates) {
      const text = (el.textContent || '').trim();
      if (text !== 'Install Chrome' && text !== 'Установить Chrome') continue;
      let node = el.parentElement;
      let banner = null;
      for (let depth = 0; node && depth < 6; depth += 1) {
        const tag = node.tagName;
        if (tag === 'BODY' || tag === 'MAIN' || tag === 'HEADER') break;
        const full = (node.textContent || '').trim();
        if (
          full.length > 0 &&
          full.length < 220 &&
          (full.indexOf('Switch to Chrome') !== -1 || full.indexOf('Перейдите на Chrome') !== -1)
        ) {
          const rect = node.getBoundingClientRect();
          if (rect.height > 0 && rect.height < 160) {
            banner = node;
          }
        }
        node = node.parentElement;
      }
      if (banner && banner.style.display !== 'none') {
        banner.style.setProperty('display', 'none', 'important');
      }
    }
  };

  const patchButtons = () => {
    const buttons = document.querySelectorAll('button, [role="button"]');
    for (const btn of buttons) {
      const aria = btn.getAttribute('aria-label');
      if (aria) {
        const nextAria = rewriteText(aria);
        if (nextAria !== aria) btn.setAttribute('aria-label', nextAria);
      }
      const walker = document.createTreeWalker(btn, NodeFilter.SHOW_TEXT);
      let textNode = walker.nextNode();
      while (textNode) {
        const next = rewriteText(textNode.nodeValue);
        if (next !== textNode.nodeValue) {
          textNode.nodeValue = next;
        }
        textNode = walker.nextNode();
      }
    }
  };

  let running = false;
  const runPass = () => {
    if (running) return;
    running = true;
    try {
      hideSwitchBanner();
      patchButtons();
    } finally {
      running = false;
    }
  };

  runPass();
  const root = document.documentElement || document;
  if (root) {
    const observer = new MutationObserver(runPass);
    observer.observe(root, {
      childList: true,
      subtree: true,
      characterData: true,
    });
  }
  document.addEventListener('DOMContentLoaded', runPass, { once: true });
})();"#;

pub(crate) fn is_chrome_web_store_url(raw_url: &str) -> bool {
    let trimmed = raw_url.trim();
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return false;
    };
    let (authority, path_and_more) = match rest.find(['/', '?', '#']) {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, h)| h)
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if host == "chromewebstore.google.com" {
        return true;
    }
    host == "chrome.google.com"
        && (path_and_more == "/webstore" || path_and_more.starts_with("/webstore/"))
}

pub(crate) fn maybe_inject_webstore_branding(frame: Option<&Frame>, frame_url: &str) {
    if !is_chrome_web_store_url(frame_url) {
        return;
    }
    let Some(frame) = frame else {
        return;
    };
    let code = CefString::from(WEBSTORE_BRANDING_SCRIPT);
    frame.execute_java_script(Some(&code), None, 0);
}

#[cfg(test)]
mod tests {
    use super::{WEBSTORE_BRANDING_SCRIPT, is_chrome_web_store_url};

    #[test]
    fn matches_only_chrome_web_store_origins() {
        assert!(is_chrome_web_store_url(
            "https://chromewebstore.google.com/detail/ublock-origin-lite/ddkjiahejlhfcafbddmgiahcphecmpfh"
        ));
        assert!(is_chrome_web_store_url("https://chromewebstore.google.com"));
        assert!(is_chrome_web_store_url(
            "https://chrome.google.com/webstore/category/extensions"
        ));
        assert!(!is_chrome_web_store_url("https://chrome.google.com/about"));
        assert!(!is_chrome_web_store_url(
            "http://chromewebstore.google.com/detail/test"
        ));
        assert!(!is_chrome_web_store_url(
            "https://chromewebstore.google.com.evil.example/detail/test"
        ));
    }

    #[test]
    fn branding_script_contains_vetra_button_replacements() {
        assert!(WEBSTORE_BRANDING_SCRIPT.contains("Add to Vetra"));
        assert!(WEBSTORE_BRANDING_SCRIPT.contains("Remove from Vetra"));
        assert!(WEBSTORE_BRANDING_SCRIPT.contains("Switch to Chrome"));
    }
}
