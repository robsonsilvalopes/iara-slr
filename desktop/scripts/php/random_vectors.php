<?php
// Reference vectors of PHP's random draw to check the Rust port (crates/alr-domain/src/random.rs),
// used in the sample draw and the calibration bootstrap.
//
// Usage (PHP 8.2 or newer, no dependencies):
//   php scripts/php/random_vectors.php > crates/alr-domain/tests/fixtures/php_random.json
//   cargo test -p alr-domain --test php_parity
//
// Only uses Random\Engine\Mt19937 and Random\Randomizer, the same calls as the web's
// SampleCalibration: shuffleArray() for the order of the draw and getInt() in the bootstrap.

declare(strict_types=1);

use Random\Engine\Mt19937;
use Random\Randomizer;

if (PHP_VERSION_ID < 80200) {
    fwrite(STDERR, "Needs PHP 8.2 or newer (Random\\Randomizer).\n");
    exit(1);
}

// Includes 0, negatives, and values above 32 bits: Mt19937 uses the low 32 bits.
$seeds = [0, 1, 7, 42, 123, 2026, 987654321, 4294967295, 4294967296 + 5, -1, -123456];

// Ranges of the bootstrap (0..n-1) and some control ones (power of two, a single value).
$ranges = [[0, 0], [0, 1], [0, 6], [0, 15], [0, 30], [0, 99], [0, 999], [0, 4095], [5, 5000]];

$out = [
    'php' => PHP_VERSION,
    'generated_at' => gmdate('c'),
    'raw' => [],
    'get_int' => [],
    'shuffle' => [],
];

foreach ($seeds as $seed) {
    // Raw output of the engine: generate() returns 4 little-endian bytes.
    $engine = new Mt19937($seed);
    $raw = [];
    for ($i = 0; $i < 20; $i++) {
        $raw[] = unpack('V', $engine->generate())[1];
    }
    $out['raw'][] = ['seed' => $seed, 'values' => $raw];

    foreach ($ranges as [$min, $max]) {
        $r = new Randomizer(new Mt19937($seed));
        $values = [];
        for ($i = 0; $i < 50; $i++) {
            $values[] = $r->getInt($min, $max);
        }
        $out['get_int'][] = ['seed' => $seed, 'min' => $min, 'max' => $max, 'values' => $values];
    }

    // The order of the draw: ascending ids shuffled (varied sizes, like real samples).
    foreach ([1, 2, 10, 31, 50, 257, 3002] as $n) {
        $r = new Randomizer(new Mt19937($seed));
        $out['shuffle'][] = ['seed' => $seed, 'n' => $n, 'values' => $r->shuffleArray(range(1, $n))];
    }
}

echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
