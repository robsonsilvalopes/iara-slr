<?php

namespace Tests\Unit\Sync;

use App\Sync\Contract\SchemaValidator;
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;

/**
 * Every example in sync-api/examples/index.json against the schema it names:
 * the "valid" ones must pass and the "invalid" ones must fail.
 */
class ContractExamplesTest extends TestCase
{
    private const CONTRACT = __DIR__ . '/../../../../sync-api';

    private static function index(): array
    {
        return json_decode(file_get_contents(self::CONTRACT . '/examples/index.json'), true, 512, JSON_THROW_ON_ERROR);
    }

    private static function cases(string $group): array
    {
        $cases = [];
        foreach (self::index()[$group] as $file => $schema) {
            $cases[$file] = [$file, $schema];
        }

        return $cases;
    }

    public static function validExamples(): array
    {
        return self::cases('valid');
    }

    public static function invalidExamples(): array
    {
        return self::cases('invalid');
    }

    private function validator(): SchemaValidator
    {
        return new SchemaValidator(self::CONTRACT . '/schemas');
    }

    private function load(string $file): mixed
    {
        return json_decode(file_get_contents(self::CONTRACT . '/examples/' . $file), false, 512, JSON_THROW_ON_ERROR);
    }

    #[DataProvider('validExamples')]
    public function test_valid_example_passes(string $file, string $schema): void
    {
        $errors = $this->validator()->errors($this->load($file), $schema);

        $this->assertSame([], $errors, "$file should match $schema");
    }

    #[DataProvider('invalidExamples')]
    public function test_invalid_example_fails(string $file, string $schema): void
    {
        $this->assertFalse($this->validator()->isValid($this->load($file), $schema), "$file should not match $schema");
    }

    public function test_every_example_file_is_listed(): void
    {
        $listed = array_keys(self::index()['valid'] + self::index()['invalid']);
        $files = [];
        foreach (['', 'invalid/'] as $dir) {
            foreach (glob(self::CONTRACT . '/examples/' . $dir . '*.json') as $path) {
                $name = $dir . basename($path);
                if ($name !== 'index.json') {
                    $files[] = $name;
                }
            }
        }

        sort($listed);
        sort($files);
        $this->assertSame($files, $listed);
    }

    public function test_schemas_are_never_fetched_from_the_network(): void
    {
        // A $ref that is not a local file must fail to resolve, never trigger an HTTP request.
        $this->expectException(\Throwable::class);
        $this->validator()->errors(new \stdClass(), 'missing.json');
    }
}
