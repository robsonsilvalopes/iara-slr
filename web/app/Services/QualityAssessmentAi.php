<?php

namespace App\Services;

use App\Models\QualityAssessment;
use App\Models\QualityQuestion;
use App\Models\Study;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\Http;

/**
 * AI quality assessment of a study: the prompt (template variables, among them [[qualityquestions]]
 * with the questions, their scores and the JSON to answer), the request to OpenRouter or Ollama,
 * and the scores, justifications and passages read back from the reply.
 *
 * The reply has one key per question code ("QA1": {"score": 1, "justification": "..."}) and an
 * "_evidence" key with the passages of the study each score is based on, as in data extraction.
 */
class QualityAssessmentAi
{
    public function __construct(private ExtractionEvidence $evidence)
    {
    }

    /**
     * The [[qualityquestions]] replacement: each question with its scores, the JSON to answer
     * and the instructions.
     *
     * @param Collection<int, QualityQuestion> $questions with their options loaded
     */
    public function questionsText(Collection $questions): string
    {
        $lines = ['Quality assessment questions:'];
        $template = [];
        foreach ($questions as $question) {
            $key = $this->keyFor($question);
            $lines[] = '';
            $lines[] = $key . ($question->dimension ? ' [' . $question->dimension . ']' : '') . ': ' . $question->question;
            $lines[] = 'Possible scores:';
            foreach ($question->options as $option) {
                $lines[] = '- ' . $this->formatScore($option->score) . ($option->description ? ': ' . $option->description : '');
            }
            $template[$key] = ['score' => null, 'justification' => ''];
        }
        $template[ExtractionEvidence::KEY] = (object) $questions->mapWithKeys(fn ($q) => [$this->keyFor($q) => []])->all();

        $first = $questions->first() ? $this->keyFor($questions->first()) : 'QA1';

        return implode("\n", $lines)
            . "\n\nAnswer with this JSON:\n"
            . json_encode($template, JSON_PRETTY_PRINT | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES)
            . "\n\nIn the json, for each question code ('{$first}', ...), give in 'score' one of the possible scores listed for that question "
            . "(the number only) and in 'justification' a short explanation (one or two sentences) based on the study. "
            . "In the '" . ExtractionEvidence::KEY . "' key, for each question code, list the passages of the study that support the score, "
            . 'copied word for word from the study text (exact sentences, no paraphrasing), at most 5 per question; '
            . 'use an empty list when the study says nothing about it. '
            . 'Use the question codes above as keys, both for the scores and inside the evidence.';
    }

    /** The prompt of a study: the template with its variables replaced. */
    public function prompt(QualityAssessment $assessment, Study $study, string $fullText, Collection $questions): string
    {
        $prompt = $assessment->template->template;
        $prompt = str_ireplace('[[id]]', (string) ($study->custom_id ?? $study->id), $prompt);
        // Before the study text, so a [[pico]] inside an article is left as it is
        $prompt = str_ireplace('[[pico]]', app(QuestionFramework::class)->text($assessment->project), $prompt);
        $prompt = str_ireplace('[[qualityquestions]]', $this->questionsText($questions), $prompt);
        $prompt = str_ireplace('[[title]]', $study->name ?? '', $prompt);

        return str_ireplace('[[fullstudy]]', $fullText, $prompt);
    }

    /**
     * Send the prompt to the assessment's provider.
     *
     * @return array{body: ?string, content: ?string, duration: int, input_tokens: int, output_tokens: int, total_tokens: int, cost: float}
     */
    public function send(QualityAssessment $assessment, string $prompt): array
    {
        $user = $assessment->responsible;
        $model = $assessment->aiModel->model_id;
        $start = microtime(true);

        if ($assessment->type === 'AI OpenRouter') {
            $response = Http::timeout(300)->withHeaders([
                'Authorization' => 'Bearer ' . $user->openrouter_api_key,
                'Content-Type' => 'application/json',
                'HTTP-Referer' => config('app.url'),
                'X-Title' => 'AILitReview Quality Assessment',
            ])->post('https://openrouter.ai/api/v1/chat/completions', [
                'model' => $model,
                'messages' => [['role' => 'user', 'content' => $prompt]],
                'temperature' => $assessment->temperature ?? 0.1,
            ]);
            $data = $response->json() ?? [];
            $usage = $data['usage'] ?? [];
            $in = (int) ($usage['prompt_tokens'] ?? 0);
            $out = (int) ($usage['completion_tokens'] ?? 0);

            return [
                'body' => $response->body(),
                'content' => $response->successful() ? ($data['choices'][0]['message']['content'] ?? null) : null,
                'duration' => (int) ((microtime(true) - $start) * 1000),
                'input_tokens' => $in,
                'output_tokens' => $out,
                'total_tokens' => (int) ($usage['total_tokens'] ?? $in + $out),
                'cost' => (float) ($usage['cost'] ?? 0),
            ];
        }

        // Ollama: the user's URL, and host.docker.internal for localhost when running in Docker
        $base = rtrim((string) $user->ollama_url, '/') . '/';
        $urls = [$base];
        if (str_contains($base, 'localhost') || str_contains($base, '127.0.0.1')) {
            $urls[] = str_replace(['localhost', '127.0.0.1'], 'host.docker.internal', $base);
        }
        $lastError = 'Unable to connect to Ollama';
        foreach ($urls as $url) {
            try {
                $response = Http::timeout(300)->connectTimeout(10)->post($url . 'api/chat', [
                    'model' => $model,
                    'messages' => [['role' => 'user', 'content' => $prompt]],
                    'stream' => false,
                    'options' => array_filter([
                        'num_ctx' => 20000,
                        'temperature' => $assessment->temperature,
                    ], fn ($v) => $v !== null),
                ]);
            } catch (\Exception $e) {
                $lastError = $e->getMessage();
                continue;
            }
            if (!$response->successful()) {
                $lastError = 'HTTP ' . $response->status() . ': ' . $response->body();
                continue;
            }
            $data = $response->json() ?? [];
            $in = (int) ($data['prompt_eval_count'] ?? 0);
            $out = (int) ($data['eval_count'] ?? 0);

            return [
                'body' => $response->body(),
                'content' => $data['message']['content'] ?? null,
                'duration' => (int) ((microtime(true) - $start) * 1000),
                'input_tokens' => $in,
                'output_tokens' => $out,
                'total_tokens' => $in + $out,
                'cost' => 0.0,
            ];
        }

        return [
            'body' => json_encode(['error' => $lastError]),
            'content' => null,
            'duration' => (int) ((microtime(true) - $start) * 1000),
            'input_tokens' => 0,
            'output_tokens' => 0,
            'total_tokens' => 0,
            'cost' => 0.0,
        ];
    }

    /**
     * The score and justification per question read from the reply, keyed by question id. A score
     * that is not one of the question's scores is left empty, with the reply's value kept in the
     * justification so the person can see what the model answered.
     *
     * @return array<int, array{score: ?float, justification: ?string}>
     */
    public function scoresFromOutput(?array $output, Collection $questions): array
    {
        if (!$output) {
            return [];
        }

        $scores = [];
        foreach ($questions as $question) {
            $answer = $output[$this->keyFor($question)] ?? null;
            if ($answer === null) {
                continue;
            }
            $value = is_array($answer) ? ($answer['score'] ?? null) : $answer;
            $justification = is_array($answer) && is_scalar($answer['justification'] ?? null)
                ? trim((string) $answer['justification']) : '';

            $score = $this->matchScore($value, $question);
            if ($score === null && $value !== null && $value !== '') {
                $justification = trim('Score given by the AI is not one of the options: ' . (is_scalar($value) ? $value : json_encode($value)) . '. ' . $justification);
            }
            $scores[$question->id] = ['score' => $score, 'justification' => $justification !== '' ? $justification : null];
        }

        return $scores;
    }

    /**
     * The passages per question, keyed by question id.
     *
     * @return array<int, string[]>
     */
    public function evidenceFromOutput(?array $output, Collection $questions): array
    {
        $fields = $questions->map(fn (QualityQuestion $q) => (object) [
            'id' => $q->id,
            'custom_id' => $this->keyFor($q),
            'name' => $q->question,
        ]);

        return $this->evidence->fromOutput($output, $fields);
    }

    public function parseJson(?string $content): ?array
    {
        return $this->evidence->parseJson($content);
    }

    /** The JSON key of a question: its code, or "Q" + id for a question without one. */
    public function keyFor(QualityQuestion $question): string
    {
        return trim((string) $question->custom_id) !== '' ? trim($question->custom_id) : 'Q' . $question->id;
    }

    /** The option score equal to the value (numbers or numeric text), or null. */
    private function matchScore(mixed $value, QualityQuestion $question): ?float
    {
        if (is_string($value)) {
            $value = str_replace(',', '.', trim($value));
        }
        if (!is_numeric($value)) {
            return null;
        }
        foreach ($question->options as $option) {
            if (abs((float) $option->score - (float) $value) < 0.0001) {
                return (float) $option->score;
            }
        }

        return null;
    }

    public function formatScore(float|string|null $score): string
    {
        if ($score === null || $score === '') {
            return '';
        }

        return rtrim(rtrim(number_format((float) $score, 2, '.', ''), '0'), '.');
    }
}
