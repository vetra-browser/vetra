use vetra_core::Language;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThirdPartyCrate {
    pub name: &'static str,
    pub version: &'static str,
    pub license: &'static str,
    pub url: &'static str,
    pub notice: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StandardLicenseText {
    pub id: &'static str,
    pub title: &'static str,
    pub text: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeaturedLinkSpec {
    pub id: &'static str,
    pub prefix: Option<&'static str>,
    pub label: String,
    pub target_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeaturedComponentSpec {
    pub id: &'static str,
    pub title: String,
    pub license_badge: &'static str,
    pub description: &'static str,
    pub note: Option<&'static str>,
    pub links: Vec<FeaturedLinkSpec>,
    pub license_text: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/third_party_crates.rs"));

pub const THIRD_PARTY_CRATES: &[ThirdPartyCrate] = GENERATED_THIRD_PARTY_CRATES;

pub const CEF_BSD_LICENSE_TEXT: &str = "\
Copyright (c) 2008-2020 Marshall A. Greenblatt. Portions Copyright (c) 2006-2009 Google Inc. All rights reserved.

Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:

  * Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.
  * Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.
  * Neither the name of Google Inc. nor the name Chromium Embedded Framework nor the names of its contributors may be used to endorse or promote products derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS \"AS IS\" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.";

pub const LUCIDE_FEATHER_LICENSE_TEXT: &str = "\
ISC License

Copyright (c) for portions of Lucide are held by Cole Bemis 2013-2023 as part of Feather (MIT). All other copyright (c) for Lucide are held by Lucide Contributors.

Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted, provided that the above copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED \"AS IS\" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

---

The MIT License (MIT) — Feather Icons

Copyright (c) 2013-2023 Cole Bemis

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the \"Software\"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.";

pub const GPUI_LICENSE_TEXT: &str = "\
Copyright (c) Zed Industries, Inc. and Contributors

Licensed under the Apache License, Version 2.0 (the \"License\");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an \"AS IS\" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.";

pub const QUICKJS_LICENSE_TEXT: &str = "\
The MIT License (MIT)

QuickJS / QuickJS-NG:
Copyright (c) 2017-2026 Fabrice Bellard
Copyright (c) 2017-2024 Charlie Gordon
Copyright (c) 2023-2026 Ben Noordhuis
Copyright (c) 2023-2026 Saúl Ibarra Corretgé

rquickjs Rust bindings:
Copyright (c) 2020-2026 Mees Delzenne (DelSkayn) and rquickjs Contributors

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the \"Software\"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.";

pub const CSSPARSER_LICENSE_TEXT: &str = "\
Copyright (c) The Servo Project Developers

This component is subject to the terms of the Mozilla Public License, v. 2.0.
If a copy of the MPL was not distributed with this file, You can obtain one at:
    https://mozilla.org/MPL/2.0/

In accordance with Section 3.2 of the Mozilla Public License 2.0, the unmodified source code of `cssparser`, `cssparser-macros`, and `dtoa-short` used in Vetra is publicly available at:
    https://github.com/servo/rust-cssparser
    https://crates.io/crates/cssparser";

pub const RESVG_TINY_SKIA_LICENSE_TEXT: &str = "\
resvg / usvg:
Copyright (c) Yevhenii Reizner and the Linebender Authors
Licensed under the Apache License, Version 2.0 or the MIT License.

tiny-skia (BSD 3-Clause License):
Copyright (c) 2006-2009 The Android Open Source Project
Copyright (c) 2011 Google Inc.
Copyright (c) 2020 Yevhenii Reizner and the Linebender Authors

Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:
1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.
3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote products derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS \"AS IS\" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.";

pub const CEF_RS_LICENSE_TEXT: &str = "\
Copyright (c) The Tauri Programme within The Commons Conservancy and cef-rs Contributors

Dual-licensed under the MIT License or the Apache License, Version 2.0, at your option.
Source repository: https://github.com/tauri-apps/cef-rs";

pub const UNICODE_V3_LICENSE_TEXT: &str = "\
UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 2016-2026 Unicode, Inc.

Unicode and the Unicode Logo are registered trademarks of Unicode, Inc. in the United States and other countries.

Permission is hereby granted, free of charge, to any person obtaining a copy of the Unicode data files and any associated documentation (the \"Data Files\") or Unicode software and any associated documentation (the \"Software\") to deal in the Data Files or Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, and/or sell copies of the Data Files or Software, and to permit persons to whom the Data Files or Software are furnished to do so, provided that either (a) this copyright and permission notice appear with all copies of the Data Files or Software, or (b) this copyright and permission notice appear in associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF THIRD PARTY RIGHTS. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES, OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall not be used in advertising or otherwise to promote the sale, use or other dealings in these Data Files or Software without prior written authorization of the copyright holder.";

pub const MIT_STANDARD_TEXT: &str = "\
MIT License

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the \"Software\"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.";

pub const APACHE_2_STANDARD_TEXT: &str = "\
Apache License
Version 2.0, January 2004
http://www.apache.org/licenses/

TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

1. Definitions.
   \"License\" shall mean the terms and conditions for use, reproduction, and distribution as defined by Sections 1 through 9 of this document.
   \"Licensor\" shall mean the copyright owner or entity authorized by the copyright owner that is granting the License.
   \"Legal Entity\" shall mean the union of the acting entity and all other entities that control, are controlled by, or are under common control with that entity.
   \"You\" (or \"Your\") shall mean an individual or Legal Entity exercising permissions granted by this License.
   \"Source\" form shall mean the preferred form for making modifications, including but not limited to software source code, documentation source, and configuration files.
   \"Object\" form shall mean any form resulting from mechanical transformation or translation of a Source form, including but not limited to compiled object code, generated documentation, and conversions to other media types.
   \"Work\" shall mean the work of authorship, whether in Source or Object form, made available under the License, as indicated by a copyright notice that is included in or attached to the work.
   \"Derivative Works\" shall mean any work, whether in Source or Object form, that is based on (or derived from) the Work and for which the editorial revisions, annotations, elaborations, or other modifications represent, as a whole, an original work of authorship.
   \"Contribution\" shall mean any work of authorship, including the original version of the Work and any modifications or additions to that Work or Derivative Works thereof, that is intentionally submitted to Licensor for inclusion in the Work by the copyright owner or by an individual or Legal Entity authorized to submit on behalf of the copyright owner.
   \"Contributor\" shall mean Licensor and any individual or Legal Entity on behalf of whom a Contribution has been received by Licensor and subsequently incorporated within the Work.

2. Grant of Copyright License. Subject to the terms and conditions of this License, each Contributor hereby grants to You a perpetual, worldwide, non-exclusive, no-charge, royalty-free, irrevocable copyright license to reproduce, prepare Derivative Works of, publicly display, publicly perform, sublicense, and distribute the Work and such Derivative Works in Source or Object form.

3. Grant of Patent License. Subject to the terms and conditions of this License, each Contributor hereby grants to You a perpetual, worldwide, non-exclusive, no-charge, royalty-free, irrevocable (except as stated in this section) patent license to make, have made, use, offer to sell, sell, import, and otherwise transfer the Work.

4. Redistribution. You may reproduce and distribute copies of the Work or Derivative Works thereof in any medium, with or without modifications, and in Source or Object form, provided that You meet the following conditions:
   (a) You must give any other recipients of the Work or Derivative Works a copy of this License; and
   (b) You must cause any modified files to carry prominent notices stating that You changed the files; and
   (c) You must retain, in the Source form of any Derivative Works that You distribute, all copyright, patent, trademark, and attribution notices from the Source form of the Work, excluding those notices that do not pertain to any part of the Derivative Works; and
   (d) If the Work includes a \"NOTICE\" text file as part of its distribution, then any Derivative Works that You distribute must include a readable copy of the attribution notices contained within such NOTICE file.

5. Submission of Contributions. Unless You explicitly state otherwise, any Contribution intentionally submitted for inclusion in the Work by You to the Licensor shall be under the terms and conditions of this License, without any additional terms or conditions.

6. Trademarks. This License does not grant permission to use the trade names, trademarks, service marks, or product names of the Licensor, except as required for reasonable and customary use in describing the origin of the Work and reproducing the content of the NOTICE file.

7. Disclaimer of Warranty. Unless required by applicable law or agreed to in writing, Licensor provides the Work (and each Contributor provides its Contributions) on an \"AS IS\" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied, including, without limitation, any warranties or conditions of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A PARTICULAR PURPOSE.

8. Limitation of Liability. In no event and under no legal theory, whether in tort (including negligence), contract, or otherwise, unless required by applicable law (such as deliberate and grossly negligent acts) or agreed to in writing, shall any Contributor be liable to You for damages, including any direct, indirect, special, incidental, or consequential damages of any character arising as a result of this License or out of the use or inability to use the Work.

9. Accepting Warranty or Additional Liability. While redistributing the Work or Derivative Works thereof, You may choose to offer, and charge a fee for, acceptance of support, warranty, indemnity, or other liability obligations and/or rights consistent with this License.";

pub const BSD_3_STANDARD_TEXT: &str = "\
BSD 3-Clause License

Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.
3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote products derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS \"AS IS\" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.";

pub const BSD_2_STANDARD_TEXT: &str = "\
BSD 2-Clause License

Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS \"AS IS\" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.";

pub const ISC_STANDARD_TEXT: &str = "\
ISC License

Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted, provided that the above copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED \"AS IS\" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.";

pub const MPL_2_STANDARD_TEXT: &str = "\
Mozilla Public License Version 2.0 (MPL-2.0)

Certain unmodified libraries compiled into Vetra (such as `cssparser` and `dtoa-short`) are licensed under the Mozilla Public License, v. 2.0.

Under Section 3.2 of the MPL-2.0 (Distribution of an Executable Form), the Covered Software in Source Code Form is available without modification from each package's upstream repository linked in the library list above (and via https://crates.io).

Full text of the Mozilla Public License Version 2.0 is available at:
    https://mozilla.org/MPL/2.0/

Covered Software is provided under this License on an \"as is\" basis, without warranty of any kind, either expressed, implied, or statutory, including, without limitation, warranties that the Covered Software is free of defects, merchantable, fit for a particular purpose or non-infringing.";

pub const ZLIB_STANDARD_TEXT: &str = "\
zlib License

This software is provided 'as-is', without any express or implied warranty. In no event will the authors be held liable for any damages arising from the use of this software.

Permission is granted to anyone to use this software for any purpose, including commercial applications, and to alter it and redistribute it freely, subject to the following restrictions:

1. The origin of this software must not be misrepresented; you must not claim that you wrote the original software. If you use this software in a product, an acknowledgment in the product documentation would be appreciated but is not required.
2. Altered source versions must be plainly marked as such, and must not be misrepresented as being the original software.
3. This notice may not be removed or altered from any source distribution.";

pub const BSL_1_STANDARD_TEXT: &str = "\
Boost Software License - Version 1.0 - August 17th, 2003

Permission is hereby granted, free of charge, to any person or organization obtaining a copy of the software and accompanying documentation covered by this license (the \"Software\") to use, reproduce, display, distribute, execute, and transmit the Software, and to prepare derivative works of the Software, and to permit third-parties to whom the Software is furnished to do so, all subject to the following:

The copyright notices in the Software and this entire statement, including the above license grant, this restriction and the following disclaimer, must be included in all copies of the Software, in whole or in part, and all derivative works of the Software, unless such copies or derivative works are solely in the form of machine-executable object code generated by a source language processor.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE, TITLE AND NON-INFRINGEMENT. IN NO EVENT SHALL THE COPYRIGHT HOLDERS OR ANYONE DISTRIBUTING THE SOFTWARE BE LIABLE FOR ANY DAMAGES OR OTHER LIABILITY, WHETHER IN CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.";

pub const CC0_1_STANDARD_TEXT: &str = "\
CC0 1.0 Universal (CC0 1.0) — Public Domain Dedication

The person who associated a work with this deed has dedicated the work to the public domain by waiving all of his or her rights to the work worldwide under copyright law, including all related and neighboring rights, to the extent allowed by law.

You can copy, modify, distribute and perform the work, even for commercial purposes, all without asking permission. In no way are the patent or trademark rights of any person affected by CC0, nor are the rights that other persons may have in the work or in how the work is used, such as publicity or privacy rights. Unless expressly stated otherwise, the person who associated a work with this deed makes no warranties about the work, and disclaims liability for all uses of the work, to the fullest extent permitted by applicable law.

Full text: https://creativecommons.org/publicdomain/zero/1.0/legalcode";

pub const STANDARD_LICENSE_TEXTS: &[StandardLicenseText] = &[
    StandardLicenseText {
        id: "mit",
        title: "MIT License",
        text: MIT_STANDARD_TEXT,
    },
    StandardLicenseText {
        id: "apache-2.0",
        title: "Apache License 2.0",
        text: APACHE_2_STANDARD_TEXT,
    },
    StandardLicenseText {
        id: "bsd-3-clause",
        title: "BSD 3-Clause License",
        text: BSD_3_STANDARD_TEXT,
    },
    StandardLicenseText {
        id: "bsd-2-clause",
        title: "BSD 2-Clause License",
        text: BSD_2_STANDARD_TEXT,
    },
    StandardLicenseText {
        id: "isc",
        title: "ISC License",
        text: ISC_STANDARD_TEXT,
    },
    StandardLicenseText {
        id: "mpl-2.0",
        title: "Mozilla Public License 2.0 (MPL-2.0)",
        text: MPL_2_STANDARD_TEXT,
    },
    StandardLicenseText {
        id: "unicode-3.0",
        title: "Unicode License v3 (Unicode-3.0)",
        text: UNICODE_V3_LICENSE_TEXT,
    },
    StandardLicenseText {
        id: "zlib",
        title: "zlib License",
        text: ZLIB_STANDARD_TEXT,
    },
    StandardLicenseText {
        id: "bsl-1.0",
        title: "Boost Software License 1.0 (BSL-1.0)",
        text: BSL_1_STANDARD_TEXT,
    },
    StandardLicenseText {
        id: "cc0-1.0",
        title: "CC0 1.0 Universal (Public Domain)",
        text: CC0_1_STANDARD_TEXT,
    },
];

pub fn build_featured_components(
    language: Language,
    engine_display: &str,
    engine_source_label: Option<&str>,
    engine_source_url: Option<&str>,
    has_live_cef_pages: bool,
) -> Vec<FeaturedComponentSpec> {
    let s = language.strings();
    let is_ru = language == Language::Russian;

    let cef_title = if engine_display.starts_with("CEF") {
        engine_display.to_string()
    } else {
        "Chromium Embedded Framework (CEF)".to_string()
    };

    let mut cef_links = Vec::new();
    if let (Some(src_label), Some(src_url)) = (engine_source_label, engine_source_url)
        && !src_label.is_empty()
        && !src_url.is_empty()
    {
        cef_links.push(FeaturedLinkSpec {
            id: "credits-link-cef-source",
            prefix: Some(s.credits_cef_source_prefix),
            label: src_label.to_string(),
            target_url: src_url.to_string(),
        });
    }
    cef_links.push(FeaturedLinkSpec {
        id: "credits-link-cef-upstream",
        prefix: Some(s.credits_cef_upstream_prefix),
        label: "github.com/chromiumembedded/cef".to_string(),
        target_url: "https://github.com/chromiumembedded/cef".to_string(),
    });
    if has_live_cef_pages {
        cef_links.push(FeaturedLinkSpec {
            id: "credits-link-cef-license",
            prefix: None,
            label: s.credits_cef_license_link.to_string(),
            target_url: "chrome://license".to_string(),
        });
        cef_links.push(FeaturedLinkSpec {
            id: "credits-link-chromium-credits",
            prefix: None,
            label: s.credits_chromium_credits_link.to_string(),
            target_url: "chrome://credits".to_string(),
        });
    }

    vec![
        FeaturedComponentSpec {
            id: "cef",
            title: cef_title,
            license_badge: "BSD-3-Clause",
            description: if is_ru {
                "Веб-движок рендеринга страниц, движок JavaScript V8 и воспроизведение медиа"
            } else {
                "Web page rendering engine, V8 JavaScript engine, and media playback"
            },
            note: Some(s.credits_chromium_note),
            links: cef_links,
            license_text: CEF_BSD_LICENSE_TEXT,
        },
        FeaturedComponentSpec {
            id: "lucide",
            title: "Lucide Icons & Feather Icons".to_string(),
            license_badge: "ISC / MIT",
            description: if is_ru {
                "Векторные иконки панелей, вкладок, меню и элементов управления"
            } else {
                "Vector icons for toolbars, tabs, menus, and interface controls"
            },
            note: None,
            links: vec![
                FeaturedLinkSpec {
                    id: "credits-link-lucide",
                    prefix: None,
                    label: "lucide.dev".to_string(),
                    target_url: "https://lucide.dev".to_string(),
                },
                FeaturedLinkSpec {
                    id: "credits-link-feather",
                    prefix: None,
                    label: "feathericons.com".to_string(),
                    target_url: "https://feathericons.com".to_string(),
                },
            ],
            license_text: LUCIDE_FEATHER_LICENSE_TEXT,
        },
        FeaturedComponentSpec {
            id: "gpui",
            title: "GPUI".to_string(),
            license_badge: "Apache-2.0",
            description: if is_ru {
                "Аппаратно-ускоренный фреймворк нативного интерфейса от Zed Industries"
            } else {
                "GPU-accelerated native user interface framework by Zed Industries"
            },
            note: None,
            links: vec![FeaturedLinkSpec {
                id: "credits-link-gpui",
                prefix: None,
                label: "github.com/zed-industries/zed".to_string(),
                target_url: "https://github.com/zed-industries/zed".to_string(),
            }],
            license_text: GPUI_LICENSE_TEXT,
        },
        FeaturedComponentSpec {
            id: "quickjs",
            title: "QuickJS & rquickjs".to_string(),
            license_badge: "MIT",
            description: if is_ru {
                "Встроенный движок JavaScript и обёртка Rust для пользовательских скриптов и горячих клавиш"
            } else {
                "Embedded JavaScript engine and Rust bindings for user scripts and keyboard shortcuts"
            },
            note: None,
            links: vec![
                FeaturedLinkSpec {
                    id: "credits-link-quickjs",
                    prefix: None,
                    label: "bellard.org/quickjs".to_string(),
                    target_url: "https://bellard.org/quickjs/".to_string(),
                },
                FeaturedLinkSpec {
                    id: "credits-link-rquickjs",
                    prefix: None,
                    label: "github.com/DelSkayn/rquickjs".to_string(),
                    target_url: "https://github.com/DelSkayn/rquickjs".to_string(),
                },
            ],
            license_text: QUICKJS_LICENSE_TEXT,
        },
        FeaturedComponentSpec {
            id: "cssparser",
            title: "Servo cssparser".to_string(),
            license_badge: "MPL-2.0",
            description: if is_ru {
                "Парсер таблиц стилей CSS для пользовательской темы оформления"
            } else {
                "CSS stylesheet parser for user interface themes"
            },
            note: None,
            links: vec![FeaturedLinkSpec {
                id: "credits-link-cssparser",
                prefix: None,
                label: "github.com/servo/rust-cssparser".to_string(),
                target_url: "https://github.com/servo/rust-cssparser".to_string(),
            }],
            license_text: CSSPARSER_LICENSE_TEXT,
        },
        FeaturedComponentSpec {
            id: "resvg",
            title: "resvg & tiny-skia".to_string(),
            license_badge: "Apache-2.0 OR MIT / BSD-3-Clause",
            description: if is_ru {
                "Векторный рендеринг SVG и растеризация иконки приложения"
            } else {
                "SVG vector rendering and application icon rasterization"
            },
            note: None,
            links: vec![
                FeaturedLinkSpec {
                    id: "credits-link-resvg",
                    prefix: None,
                    label: "github.com/linebender/resvg".to_string(),
                    target_url: "https://github.com/linebender/resvg".to_string(),
                },
                FeaturedLinkSpec {
                    id: "credits-link-tiny-skia",
                    prefix: None,
                    label: "github.com/linebender/tiny-skia".to_string(),
                    target_url: "https://github.com/linebender/tiny-skia".to_string(),
                },
            ],
            license_text: RESVG_TINY_SKIA_LICENSE_TEXT,
        },
        FeaturedComponentSpec {
            id: "cef-rs",
            title: "cef-rs".to_string(),
            license_badge: "Apache-2.0 OR MIT",
            description: if is_ru {
                "Привязки Rust к Chromium Embedded Framework от проекта Tauri"
            } else {
                "Rust bindings for Chromium Embedded Framework by the Tauri project"
            },
            note: None,
            links: vec![FeaturedLinkSpec {
                id: "credits-link-cef-rs",
                prefix: None,
                label: "github.com/tauri-apps/cef-rs".to_string(),
                target_url: "https://github.com/tauri-apps/cef-rs".to_string(),
            }],
            license_text: CEF_RS_LICENSE_TEXT,
        },
        FeaturedComponentSpec {
            id: "icu4x",
            title: "ICU4X".to_string(),
            license_badge: "Unicode-3.0",
            description: if is_ru {
                "Обработка текста Unicode, локалей и интернационализации"
            } else {
                "Unicode text processing, locales, and internationalization"
            },
            note: None,
            links: vec![FeaturedLinkSpec {
                id: "credits-link-icu4x",
                prefix: None,
                label: "github.com/unicode-org/icu4x".to_string(),
                target_url: "https://github.com/unicode-org/icu4x".to_string(),
            }],
            license_text: UNICODE_V3_LICENSE_TEXT,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_collected_third_party_crates_cover_runtime_deps_and_exclude_workspace_or_build_only() {
        assert!(
            THIRD_PARTY_CRATES.len() >= 100,
            "expected >=100 runtime third-party crates, got {}",
            THIRD_PARTY_CRATES.len()
        );

        let names: Vec<&str> = THIRD_PARTY_CRATES.iter().map(|c| c.name).collect();
        for expected in [
            "gpui",
            "rquickjs",
            "cssparser",
            "resvg",
            "tiny-skia",
            "icu_collections",
        ] {
            assert!(
                names.contains(&expected),
                "expected runtime crate {expected:?} in THIRD_PARTY_CRATES"
            );
        }
        for excluded in [
            "vetra-app",
            "vetra-core",
            "vetra-ui",
            "vetra-engine",
            "vetra-engine-cef",
            "download-cef",
            "embed-resource",
            "ureq",
            "clap",
            "bzip2",
            "tar",
        ] {
            assert!(
                !names.contains(&excluded),
                "did not expect workspace or build-only crate {excluded:?} in THIRD_PARTY_CRATES"
            );
        }

        for pair in THIRD_PARTY_CRATES.windows(2) {
            let a = (pair[0].name.to_ascii_lowercase(), pair[0].version);
            let b = (pair[1].name.to_ascii_lowercase(), pair[1].version);
            assert!(
                a < b,
                "expected THIRD_PARTY_CRATES to be strictly sorted and deduplicated: {:?} vs {:?}",
                pair[0],
                pair[1]
            );
        }

        for entry in THIRD_PARTY_CRATES {
            assert!(!entry.name.is_empty());
            assert!(!entry.version.is_empty());
            assert!(!entry.license.is_empty());
            assert!(entry.url.starts_with("https://") || entry.url.starts_with("http://"));
        }
    }

    #[test]
    fn standard_license_texts_cover_all_runtime_spdx_families() {
        let ids: Vec<&str> = STANDARD_LICENSE_TEXTS.iter().map(|l| l.id).collect();
        for required in [
            "mit",
            "apache-2.0",
            "bsd-3-clause",
            "bsd-2-clause",
            "isc",
            "mpl-2.0",
            "unicode-3.0",
            "zlib",
            "bsl-1.0",
            "cc0-1.0",
        ] {
            let item = STANDARD_LICENSE_TEXTS
                .iter()
                .find(|l| l.id == required)
                .unwrap_or_else(|| {
                    panic!("missing standard license text {required:?}, present={ids:?}")
                });
            assert!(item.text.len() > 120, "expected full text for {required}");
        }
    }

    #[test]
    fn featured_components_include_cef_source_chromium_credits_lucide_gpui_and_quickjs() {
        let components = build_featured_components(
            Language::Russian,
            "CEF 158.0.7+g8900448 (Chromium 158.0.8127.108)",
            Some("github.com/vetra-browser/cef-builds"),
            Some("https://github.com/vetra-browser/cef-builds"),
            true,
        );
        let ids: Vec<&str> = components.iter().map(|c| c.id).collect();
        for required in [
            "cef",
            "lucide",
            "gpui",
            "quickjs",
            "cssparser",
            "resvg",
            "cef-rs",
            "icu4x",
        ] {
            assert!(
                ids.contains(&required),
                "missing featured component {required:?}"
            );
        }

        let cef = components.iter().find(|c| c.id == "cef").unwrap();
        assert!(cef.title.contains("CEF 158.0.7+g8900448"));
        assert!(cef.license_text.contains("Marshall A. Greenblatt"));
        let cef_urls: Vec<&str> = cef.links.iter().map(|l| l.target_url.as_str()).collect();
        assert!(cef_urls.contains(&"https://github.com/vetra-browser/cef-builds"));
        assert!(cef_urls.contains(&"https://github.com/chromiumembedded/cef"));
        assert!(cef_urls.contains(&"chrome://license"));
        assert!(cef_urls.contains(&"chrome://credits"));

        let lucide = components.iter().find(|c| c.id == "lucide").unwrap();
        assert!(lucide.license_text.contains("Cole Bemis"));
        assert!(lucide.license_text.contains("Lucide Contributors"));

        // Stub mode omits live chrome:// links while keeping upstream links intact.
        let stub_components =
            build_featured_components(Language::English, "stub", None, None, false);
        let stub_cef = stub_components.iter().find(|c| c.id == "cef").unwrap();
        assert!(
            stub_cef
                .links
                .iter()
                .all(|l| !l.target_url.starts_with("chrome://"))
        );
    }
}
