<?php
// Vetores de referência do sorteio do PHP para conferir a porta em Rust
// (crates/alr-domain/src/random.rs), usada no sorteio da amostra e no bootstrap da calibração.
//
// Uso (PHP 8.2 ou mais novo, sem dependências):
//   php scripts/php/random_vectors.php > crates/alr-domain/tests/fixtures/php_random.json
//   cargo test -p alr-domain --test php_parity
//
// Só usa Random\Engine\Mt19937 e Random\Randomizer, as mesmas chamadas do
// SampleCalibration da web: shuffleArray() para a ordem do sorteio e getInt() no bootstrap.

declare(strict_types=1);

use Random\Engine\Mt19937;
use Random\Randomizer;

if (PHP_VERSION_ID < 80200) {
    fwrite(STDERR, "Precisa do PHP 8.2 ou mais novo (Random\\Randomizer).\n");
    exit(1);
}

// Inclui 0, negativos e valores acima de 32 bits: o Mt19937 usa os 32 bits de baixo.
$seeds = [0, 1, 7, 42, 123, 2026, 987654321, 4294967295, 4294967296 + 5, -1, -123456];

// Intervalos do bootstrap (0..n-1) e alguns de controle (potência de dois, um só valor).
$ranges = [[0, 0], [0, 1], [0, 6], [0, 15], [0, 30], [0, 99], [0, 999], [0, 4095], [5, 5000]];

$out = [
    'php' => PHP_VERSION,
    'generated_at' => gmdate('c'),
    'raw' => [],
    'get_int' => [],
    'shuffle' => [],
];

foreach ($seeds as $seed) {
    // Saída bruta do motor: generate() devolve 4 bytes little-endian.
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

    // A ordem do sorteio: ids crescentes embaralhados (tamanhos variados, como amostras reais).
    foreach ([1, 2, 10, 31, 50, 257, 3002] as $n) {
        $r = new Randomizer(new Mt19937($seed));
        $out['shuffle'][] = ['seed' => $seed, 'n' => $n, 'values' => $r->shuffleArray(range(1, $n))];
    }
}

echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
