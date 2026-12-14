<?php

namespace App\Services;

use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Facades\Log;

/**
 * Reasoning effort of the OpenRouter screenings: the levels each model accepts (from OpenRouter's model list)
 * and the request parameter. A screening without an effort sends no parameter (the model's own behaviour).
 */
class ReasoningEffort
{
    /** Levels a screening can use, from least to most reasoning */
    public const LEVELS = ['none', 'minimal', 'low', 'medium', 'high'];

    /** Default when the model accepts it: best recall in title and abstract screening (Heller et al., 2026) */
    public const PREFERRED = 'medium';

    public const MODELS_URL = 'https://openrouter.ai/api/v1/models';

    private const CACHE_KEY = 'openrouter.models.reasoning';

    private const CACHE_SECONDS = 6 * 3600;

    /**
     * Levels the model accepts and the one to preselect; null when OpenRouter's model list can't be read.
     * A model without reasoning, or one that doesn't let the effort be chosen, has no levels.
     *
     * @return array{levels: string[], default: ?string}|null
     */
    public function forModel(string $modelId): ?array
    {
        $models = $this->models();
        if ($models === null) {
            return null;
        }

        return self::levelsFrom($models[$modelId] ?? null);
    }

    /**
     * Levels and default from a model's "reasoning" object of GET /api/v1/models: supported_efforts lists the
     * accepted levels (null: all of them; absent: the effort can't be chosen), default_effort is the model's own
     * level, and mandatory models can't turn reasoning off ("none").
     *
     * @return array{levels: string[], default: ?string}
     */
    public static function levelsFrom(?array $reasoning): array
    {
        if (!$reasoning || !array_key_exists('supported_efforts', $reasoning)) {
            return ['levels' => [], 'default' => null];
        }

        $supported = $reasoning['supported_efforts'];
        $levels = array_values(array_filter(self::LEVELS, fn ($level) => $supported === null || in_array($level, (array) $supported, true)));
        if (!empty($reasoning['mandatory'])) {
            $levels = array_values(array_diff($levels, ['none']));
        }
        if (!$levels) {
            return ['levels' => [], 'default' => null];
        }

        $modelDefault = $reasoning['default_effort'] ?? null;
        $default = match (true) {
            in_array(self::PREFERRED, $levels, true) => self::PREFERRED,
            in_array($modelDefault, $levels, true) => $modelDefault,
            // The model's default is above the levels offered here (xhigh, max): the highest one
            default => end($levels),
        };

        return ['levels' => $levels, 'default' => $default];
    }

    /**
     * Effort to store for a new screening: only OpenRouter screenings have one, and only a level the model
     * accepts. When OpenRouter's model list can't be read the level is kept (it was valid when offered).
     *
     * @throws \InvalidArgumentException with the message for the user
     */
    public function resolve(string $tipo, ?string $modelId, ?string $effort): ?string
    {
        if ($tipo !== 'AI OpenRouter' || $effort === null || $effort === '') {
            return null;
        }
        if (!in_array($effort, self::LEVELS, true)) {
            throw new \InvalidArgumentException('Invalid reasoning effort.');
        }

        $model = $modelId ? $this->forModel($modelId) : null;
        if ($model !== null && !in_array($effort, $model['levels'], true)) {
            throw new \InvalidArgumentException($model['levels']
                ? 'The selected model does not accept the reasoning effort "' . $effort . '" (accepted: ' . implode(', ', $model['levels']) . ').'
                : 'The selected model does not let the reasoning effort be chosen.');
        }

        return $effort;
    }

    /**
     * Extra body of the chat/completions request for this effort (nothing when the screening has none).
     */
    public static function requestParameters(?string $effort): array
    {
        return in_array($effort, self::LEVELS, true) ? ['reasoning' => ['effort' => $effort]] : [];
    }

    /**
     * Reasoning tokens of a chat/completions response (part of completion_tokens and charged as output).
     */
    public static function tokensFrom(?array $usage): ?int
    {
        $tokens = $usage['completion_tokens_details']['reasoning_tokens'] ?? null;

        return is_numeric($tokens) ? (int) $tokens : null;
    }

    /**
     * Each OpenRouter model's "reasoning" object by model id, cached; null when the list can't be read
     * (not cached, so the next request tries again).
     *
     * @return array<string, ?array>|null
     */
    private function models(): ?array
    {
        $cached = Cache::get(self::CACHE_KEY);
        if (is_array($cached)) {
            return $cached;
        }

        try {
            $models = [];
            $url = self::MODELS_URL;
            // The list may come in pages (links.next); a few pages at most
            for ($page = 0; $url && $page < 10; $page++) {
                $response = Http::acceptJson()->timeout(20)->get($url);
                if (!$response->successful()) {
                    Log::warning('ReasoningEffort: OpenRouter model list unavailable', ['status' => $response->status()]);
                    return null;
                }
                foreach ($response->json('data') ?? [] as $model) {
                    if (isset($model['id'])) {
                        $models[$model['id']] = $model['reasoning'] ?? null;
                    }
                }
                $next = $response->json('links.next');
                $url = is_string($next) && $next !== '' ? (str_starts_with($next, 'http') ? $next : 'https://openrouter.ai' . $next) : null;
            }
        } catch (\Throwable $e) {
            Log::warning('ReasoningEffort: error reading the OpenRouter model list', ['error' => $e->getMessage()]);
            return null;
        }

        Cache::put(self::CACHE_KEY, $models, self::CACHE_SECONDS);

        return $models;
    }
}
