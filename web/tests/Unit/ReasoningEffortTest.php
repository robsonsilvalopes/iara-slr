<?php

namespace Tests\Unit;

use App\Services\ReasoningEffort;
use PHPUnit\Framework\TestCase;

class ReasoningEffortTest extends TestCase
{
    public function test_levels_follow_the_models_supported_efforts(): void
    {
        $this->assertSame(
            ['levels' => ['none', 'low', 'medium', 'high'], 'default' => 'medium'],
            ReasoningEffort::levelsFrom(['supported_efforts' => ['max', 'high', 'medium', 'low', 'none'], 'default_effort' => 'high'])
        );
    }

    public function test_null_supported_efforts_means_every_level(): void
    {
        $this->assertSame(ReasoningEffort::LEVELS, ReasoningEffort::levelsFrom(['supported_efforts' => null])['levels']);
    }

    public function test_a_model_without_effort_selection_has_no_levels(): void
    {
        $this->assertSame(['levels' => [], 'default' => null], ReasoningEffort::levelsFrom(null));
        $this->assertSame(['levels' => [], 'default' => null], ReasoningEffort::levelsFrom(['mandatory' => false]));
        $this->assertSame(['levels' => [], 'default' => null], ReasoningEffort::levelsFrom(['supported_efforts' => ['max', 'xhigh']]));
    }

    public function test_mandatory_reasoning_cannot_be_turned_off(): void
    {
        $this->assertNotContains('none', ReasoningEffort::levelsFrom(['supported_efforts' => null, 'mandatory' => true])['levels']);
    }

    public function test_default_falls_back_to_the_models_own_then_the_highest(): void
    {
        $this->assertSame('low', ReasoningEffort::levelsFrom(['supported_efforts' => ['high', 'low'], 'default_effort' => 'low'])['default']);
        $this->assertSame('high', ReasoningEffort::levelsFrom(['supported_efforts' => ['xhigh', 'high', 'low'], 'default_effort' => 'xhigh'])['default']);
    }

    public function test_request_parameters_only_for_a_known_level(): void
    {
        $this->assertSame(['reasoning' => ['effort' => 'medium']], ReasoningEffort::requestParameters('medium'));
        $this->assertSame([], ReasoningEffort::requestParameters(null));
        $this->assertSame([], ReasoningEffort::requestParameters('extreme'));
    }

    public function test_reasoning_tokens_from_usage(): void
    {
        $this->assertSame(42, ReasoningEffort::tokensFrom(['completion_tokens_details' => ['reasoning_tokens' => 42]]));
        $this->assertNull(ReasoningEffort::tokensFrom(['completion_tokens' => 10]));
        $this->assertNull(ReasoningEffort::tokensFrom(null));
    }
}
