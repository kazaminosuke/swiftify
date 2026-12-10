// SPDX-License-Identifier: GPL-3.0-or-later
// Wikidata, Wikipedia and Commons replies for tst_artistinfo, cut to what is
// read. kept apart from the test: moc takes a // inside a raw string that
// runs over lines for a comment, and loses the test class after it
#pragma once

// a Wikidata item as wbgetentities gives it
inline const char *kEntity = R"({
  "id": "Q26897",
  "descriptions": {"en": {"language": "en", "value": "Japanese electropop girl group"}},
  "claims": {
    "P571": [{"rank": "normal", "mainsnak": {"snaktype": "value", "datavalue": {"value": {"time": "+2000-00-00T00:00:00Z", "precision": 9}}}}],
    "P740": [{"rank": "normal", "mainsnak": {"snaktype": "value", "datavalue": {"value": {"id": "Q23436"}}}}],
    "P136": [{"rank": "deprecated", "mainsnak": {"snaktype": "value", "datavalue": {"value": {"id": "Q1"}}}},
             {"rank": "normal", "mainsnak": {"snaktype": "value", "datavalue": {"value": {"id": "Q1132127"}}}},
             {"rank": "normal", "mainsnak": {"snaktype": "value", "datavalue": {"value": {"id": "Q373342"}}}}],
    "P856": [{"rank": "normal", "mainsnak": {"snaktype": "value", "datavalue": {"value": "https://www.perfume-web.jp/"}}}],
    "P434": [{"rank": "normal", "mainsnak": {"snaktype": "value", "datavalue": {"value": "dab5a2e1-9c4b-4d46-b2b1-8c3b6c1fbe86"}}}],
    "P154": [{"rank": "normal", "mainsnak": {"snaktype": "value", "datavalue": {"value": "Perfume logo.svg"}}}],
    "P109": [{"rank": "normal", "mainsnak": {"snaktype": "somevalue"}}]
  }
})";

inline const char *kLabels = R"({
  "Q23436": {"labels": {"en": {"value": "Hiroshima"}, "ja": {"value": "広島市"}}},
  "Q1132127": {"labels": {"en": {"value": "electropop"}}},
  "Q373342": {"labels": {"en": {"value": "J-pop"}, "ja": {"value": "J-POP"}}}
})";

inline const char *kOneNamed = R"({
      "Q1": {"labels": {"en": {"value": "YOASOBI"}}, "aliases": {}},
      "Q2": {"labels": {"en": {"value": "Yoasobi Tribute Band"}}, "aliases": {}}
    })";

inline const char *kTwoNamed = R"({
      "Q10": {"labels": {"en": {"value": "Perfume"}}, "aliases": {}},
      "Q11": {"labels": {"en": {"value": "Perfume Genius"}}, "aliases": {"en": [{"value": "perfume"}]}}
    })";

inline const char *kCommons = R"({"query": {"pages": [
      {"title": "File:Perfume logo.svg", "imageinfo": [{
        "thumburl": "https://thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/Perfume_logo.svg/960px-Perfume_logo.svg.png?utm_source=commons.wikimedia.org&utm_campaign=imageinfo",
        "descriptionurl": "https://commons.wikimedia.org/wiki/File:Perfume_logo.svg",
        "extmetadata": {"Artist": {"value": "<a href='//x'>Some&nbsp;Designer</a>"},
                        "LicenseShortName": {"value": "Public domain"}}}]},
      {"title": "File:Signature.svg", "imageinfo": [{
        "thumburl": "https://example.com/signature.png",
        "descriptionurl": "https://commons.wikimedia.org/wiki/File:Signature.svg"}]}
    ]}})";
