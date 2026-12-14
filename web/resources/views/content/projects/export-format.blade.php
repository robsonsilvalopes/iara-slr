{{--
    Field reference of the project export JSON, downloaded as Markdown from the Export / Import
    Project modal. Rendered as plain text: use {!! !!} so nothing is HTML-escaped.
--}}
# Project export file: field reference

This file describes the JSON made by **Export / Import Project** and read by the import (on the
project page and when creating a project). You can also write such a file by hand or with another
tool, as long as it follows the fields below.

## General rules

- The file is a single JSON object, encoded in UTF-8.
- `format` must be `"{!! $format !!}"`; any other file is refused.
- Each section is optional. Only the sections present in the file can be imported, and the person
  importing chooses which of them to bring in.
- Unknown fields are ignored. Text values are trimmed; empty texts count as missing.
- **Protocol** and **Research Question Framework** replace the project's current values.
- The list sections (search strings, research questions, criteria, prompt templates) are **added**
  to the project's existing items. An item whose text already exists in the project (ignoring case
  and extra spaces) is skipped, and so is an item missing a required field.

## Top-level fields

| Field | Type | Required | Description |
|---|---|---|---|
| `format` | string | yes | File identifier. Always `"{!! $format !!}"`. |
| `version` | integer | no | Version of this file format. Currently `1`. |
| `exported_at` | string | no | Date and time of the export (ISO 8601, e.g. `2026-01-31T14:05:00+00:00`). Informative only. |
| `project` | object | no | `{ "name": string }`: name of the exported project. When creating a project from the file, it fills the name field if that is empty. |
| `sections` | array of strings | no | Sections included in the file. Informative only: the import looks at the section fields themselves. |
@foreach ($sections as $key => $label)
| `{!! $key !!}` | {!! in_array($key, ['protocol', 'question_framework', 'quality_assessment', 'sample_calibration']) ? 'object' : 'array of objects' !!} | no | {!! $label !!} (see below). |
@endforeach

## `protocol` (object)

| Field | Type | Description |
|---|---|---|
| `description` | string or null | Description of the review. |
| `objective` | string or null | Objective of the review. |
| `research_time_interval` | string or null | Period covered by the review, free text (e.g. `2015-2025`). Up to 255 characters. |
| `area` | string or null | Research area. Up to 255 characters. |
| `type_of_publication` | string or null | Types of publication considered (e.g. `Journal articles, conference papers`). Up to 255 characters. |

Only the fields present in the object are changed; `null` or an empty text clears the field. When
creating a project from the file, these values fill the form fields instead.

## `question_framework` (object)

| Field | Type | Description |
|---|---|---|
| `framework` | string or null | Framework key (table below). An unknown key or `null` removes the framework. |
| `elements` | array of objects | The framework elements, at most 12 (table below). |
| `search_date_limit` | boolean | Whether the search string drafts limit the publication date. Only kept as `true` when both dates are valid. |
| `search_date_from` | string or null | Start of the publication date range, `YYYY-MM-DD`. |
| `search_date_to` | string or null | End of the publication date range, `YYYY-MM-DD`, on or after `search_date_from`. |

Framework keys:

| Key | Name | Typical use | Element keys |
|---|---|---|---|
@foreach ($frameworks as $key => [$name, $use, $elements])
| `{!! $key !!}` | {!! $name !!} | {!! $use !!} | {!! $elements ? collect($elements)->map(fn ($label, $k) => '`' . $k . '` ' . $label)->implode(', ') : 'any (your own elements)' !!} |
@endforeach

Each element:

| Field | Type | Description |
|---|---|---|
| `key` | string | Element key, up to 10 characters. For the predefined frameworks it must be one of the keys above (other elements are dropped); for `custom` it is optional and made from the label when missing. |
| `label` | string | Element name. For the predefined frameworks the standard name is used; for `custom` it is required (up to 100 characters). |
| `description` | string | What the element means in this review. Up to 5000 characters. |
| `keywords` | array of strings | Search terms of the element (synonyms joined with OR in the drafts). Up to 60 terms of 200 characters; a single text separated by new lines, `;` or `,` is also accepted. |
| `not_applicable` | boolean | The element does not apply to this review. |
| `search` | boolean | The element's keywords go into the search string drafts. |

## `search_strings` (array)

| Field | Type | Required | Description |
|---|---|---|---|
| `database` | string | yes | Name of the database or source (e.g. `Scopus`). Up to 250 characters. |
| `api_source` | string or null | no | API used to run the search from the application: {!! collect($apiSources)->map(fn ($name, $k) => '`' . $k . '` (' . $name . ')')->implode(', ') !!}, or `null` for none. Other values become `null`. |
| `string` | string | yes | The search string. |

An item with the same `database` and `string` as an existing one is skipped.

## `research_questions` (array)

| Field | Type | Required | Description |
|---|---|---|---|
| `custom_id` | string | no | Question code, e.g. `RQ1`. Kept when the project does not use it yet; otherwise, or when missing, the next free `RQn` is given. Up to 30 characters. |
| `research_question` | string | yes | The research question. |
| `answer` | string or null | no | Answer to the question, when the review has one. |

## `inclusion_criteria` (array)

| Field | Type | Required | Description |
|---|---|---|---|
| `custom_id` | string | no | Criterion code, e.g. `IC1`. Same rule as the question codes (next free `ICn`). |
| `inclusion_criteria` | string | yes | Text of the inclusion criterion. |

## `exclusion_criteria` (array)

| Field | Type | Required | Description |
|---|---|---|---|
| `custom_id` | string | no | Criterion code, e.g. `EC1`. Same rule as the question codes (next free `ECn`). |
| `exclusion_criteria` | string | yes | Text of the exclusion criterion. |

## `prompt_templates` (array)

| Field | Type | Required | Description |
|---|---|---|---|
| `name` | string | yes | Template name. Up to 255 characters. |
| `type` | string | yes | Review step the template is used in: {!! collect($templateTypes)->map(fn ($desc, $k) => '`' . $k . '` (' . $desc . ')')->implode(', ') !!}. Other values are skipped. |
| `template` | string | yes | The prompt text. |

An item with the same `type`, `name` and `template` as an existing one is skipped.

## `quality_assessment` (object)

The optional quality assessment phase of the project: whether it is on, and its questions.

| Field | Type | Description |
|---|---|---|
| `enabled` | boolean | Whether the project uses the quality assessment phase. `true` turns the phase on in the project; `false` never turns it off. |
| `questions` | array of objects | The quality assessment questions (table below). |

Each question:

| Field | Type | Required | Description |
|---|---|---|---|
| `custom_id` | string | no | Question code, e.g. `QA1`. Kept when the project does not use it yet; otherwise, or when missing, the next free `QAn` is given. Up to 30 characters. |
| `dimension` | string or null | no | Quality dimension the question assesses (e.g. `Rigor`, `Credibility`). Up to 255 characters. |
| `question` | string | yes | The question. A question whose text already exists in the project is skipped. |
| `options` | array of objects | yes | The scores the question can get, at least one and at most 20: `{ "score": number, "description": string or null }`, where `description` says when to apply the score. Scores that are not numbers, and repeated scores, are dropped; a question left without scores is skipped. |

## `sample_calibration` (object)

The optional sample calibration of the initial selection: whether it is on, and the thresholds an AI screening configuration must reach on a random sample screened by people before it screens the rest of the studies. The sample, the screenings and the decisions are not exported.

| Field | Type | Description |
|---|---|---|
| `enabled` | boolean | Whether the project uses the sample calibration. `true` turns it on in the project; `false` never turns it off. |
| `thresholds` | object | The thresholds (table below). Missing or invalid values get the default. |

Thresholds:

| Field | Type | Default | Description |
|---|---|---|---|
| `recall` | number (0 to 1) | 0.90 | Minimum recall of the AI against the human decisions on the sample. |
| `kappa` | number (-1 to 1) | 0.80 | Minimum Cohen's kappa against the human decisions on the sample. |
| `min_included` | integer | 30 | Minimum number of studies included by people in the sample; with fewer, the sample is insufficient. |
| `margin` | number (0 to 0.5) | 0.03 | A configuration approved by less than this margin above a threshold is borderline and needs confirmation. |
| `fraction` | number (0.01 to 1) | 0.20 | Suggested fraction of the studies for the sample. |
| `require_ci` | boolean | false | Also require the lower bound of the 95% bootstrap interval to reach the thresholds. |

## Example

```json
{
    "format": "{!! $format !!}",
    "version": 1,
    "exported_at": "2026-01-31T14:05:00+00:00",
    "project": { "name": "Example review" },
    "sections": ["protocol", "question_framework", "search_strings", "research_questions", "inclusion_criteria", "exclusion_criteria", "prompt_templates", "quality_assessment", "sample_calibration"],
    "protocol": {
        "description": "Systematic review of an example topic.",
        "objective": "Map the approaches reported for the example topic.",
        "research_time_interval": "2015-2025",
        "area": "Computer science",
        "type_of_publication": "Journal articles, conference papers"
    },
    "question_framework": {
        "framework": "pcc",
        "elements": [
            { "key": "P", "label": "Population", "description": "Who the studies are about.", "keywords": ["term a", "term b"], "not_applicable": false, "search": true },
            { "key": "C", "label": "Concept", "description": "What is studied.", "keywords": ["term c"], "not_applicable": false, "search": true },
            { "key": "Co", "label": "Context", "description": "Where it happens.", "keywords": [], "not_applicable": false, "search": false }
        ],
        "search_date_limit": true,
        "search_date_from": "2015-01-01",
        "search_date_to": "2025-12-31"
    },
    "search_strings": [
        { "database": "Scopus", "api_source": "scopus", "string": "TITLE-ABS-KEY((\"term a\" OR \"term b\") AND \"term c\")" }
    ],
    "research_questions": [
        { "custom_id": "RQ1", "research_question": "Which approaches are reported?", "answer": null }
    ],
    "inclusion_criteria": [
        { "custom_id": "IC1", "inclusion_criteria": "Primary studies about the topic." }
    ],
    "exclusion_criteria": [
        { "custom_id": "EC1", "exclusion_criteria": "Studies not written in English." }
    ],
    "prompt_templates": [
        { "name": "Title and abstract screening", "type": "initial", "template": "Assess whether the study meets the criteria..." }
    ],
    "quality_assessment": {
        "enabled": true,
        "questions": [
            {
                "custom_id": "QA1",
                "dimension": "Rigor",
                "question": "Are the aims of the research clearly stated?",
                "options": [
                    { "score": 1, "description": "Aims stated explicitly" },
                    { "score": 0.5, "description": "Aims implied" },
                    { "score": 0, "description": "Aims not stated" }
                ]
            }
        ]
    },
    "sample_calibration": {
        "enabled": true,
        "thresholds": { "recall": 0.9, "kappa": 0.8, "min_included": 30, "margin": 0.03, "fraction": 0.2, "require_ci": false }
    }
}
```
