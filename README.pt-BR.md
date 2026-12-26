# reparquet

[![ci](https://github.com/LeonardoPizzoquero/reparquet/actions/workflows/ci.yml/badge.svg)](https://github.com/LeonardoPizzoquero/reparquet/actions/workflows/ci.yml)
[![Licença: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Deixa arquivos Parquet menores sem perder nenhuma linha. [English](README.md)

```console
$ reparquet yellow_tripdata_2024-01.parquet
yellow_tripdata_2024-01.small.parquet: 49961641 -> 32727018 bytes (-34.5%), 2964624 rows, row order: leading columns, 151.9 s
```

O Parquet comprime cada coluna separadamente, então o arquivo encolhe quando valores parecidos ficam perto uns dos
outros. O reparquet procura a ordem de linhas que faz isso melhor e a melhor codificação para cada coluna. O resultado é
um arquivo Parquet comum, que qualquer leitor abre.

**A ordem das linhas muda.** Se ela importa para você, use `--keep-order`: aí só as codificações mudam.

## Resultados

Quinze tabelas reais que o programa nunca tinha visto, medidas uma única vez com uma versão congelada. Os dois lados usam
Zstandard nível 9 e os mesmos grupos de linhas, então a diferença vem só da ordem e das codificações.

| Tabela | Linhas | Antes | Depois | Mudança |
|---|---:|---:|---:|---:|
| Casos de dengue, Brasil, 2024 | 905.779 | 3,98 MB | 1,70 MB | **-57%** |
| Casos de dengue, Brasil, 2013 | 495.534 | 2,21 MB | 0,97 MB | **-56%** |
| Locais de votação, Brasil | 219.982 | 13,98 MB | 6,62 MB | **-53%** |
| Candidatos, Paraná, 2012 | 31.546 | 2,28 MB | 1,41 MB | **-38%** |
| Crimes, Chicago, 2024 | 200.000 | 9,51 MB | 5,96 MB | **-37%** |
| Qualidade do ar, Pequim | 420.768 | 5,56 MB | 3,70 MB | **-33%** |
| Candidatos, Rio Grande do Sul, 2004 | 24.991 | 1,62 MB | 1,15 MB | **-29%** |
| Postos de combustível, Brasil | 45.949 | 2,51 MB | 1,81 MB | **-28%** |
| Terremotos, um mês | 10.741 | 0,65 MB | 0,50 MB | **-24%** |
| Acessos a um site (hits, ClickHouse) | 1.000.000 | 72,73 MB | 56,38 MB | **-22%** |
| Meteoros, SonotaCo, 2012 | 27.237 | 8,96 MB | 7,09 MB | **-21%** |
| Cobertura florestal | 581.012 | 6,43 MB | 5,18 MB | **-19%** |
| Endereços do censo, Alagoas | 369.961 | 6,33 MB | 5,37 MB | **-15%** |
| Órbitas de meteoros, GMN | 107.595 | 36,43 MB | 31,19 MB | **-14%** |
| Clientes de banco | 45.211 | 0,29 MB | 0,27 MB | **-9%** |

A média é **-30%**. Nas mesmas tabelas, ordenar por todas as colunas, começando pelas que têm menos valores, que é o
conselho comum, dá -12% e aumenta quatro delas. Escolher as codificações sem mexer nas linhas dá -14%.

"Antes" é a tabela gravada pelo PyArrow no nível 9. Arquivos gravados com outras opções mudam mais ou menos do que isso.
O PyArrow e o DuckDB leram todos os resultados e encontraram as mesmas linhas, e o PyArrow leu tão rápido quanto antes.

### Quando ajuda menos

- Tabelas que já estão numa boa ordem, como uma medição por minuto. O programa percebe e mantém a ordem.
- Colunas de números decimais medidos, em que quase nenhum valor se repete.
- Em três das quinze tabelas, todo o ganho veio das codificações.

## Instalação

```console
pip install reparquet          # ou: uvx reparquet pedidos.parquet
```

As [versões](https://github.com/LeonardoPizzoquero/reparquet/releases) têm o programa sozinho, sem Python. Com o Rust 1.88 ou
mais novo: `cargo install --git https://github.com/LeonardoPizzoquero/reparquet`.

## Uso

```console
reparquet pedidos.parquet                      # grava pedidos.small.parquet
reparquet pedidos.parquet -o saida.parquet     # outro nome
reparquet *.parquet --level 19                 # mais lento, menor
reparquet pedidos.parquet --keep-order         # as linhas ficam onde estão
reparquet pedidos.parquet --json               # um objeto JSON por arquivo, para scripts e agentes
```

Em Python:

```python
import reparquet

report = reparquet.shrink("pedidos.parquet", "menor.parquet")
print(f"{report.saving:.0%} menor")
```

Em Rust:

```rust
let report = reparquet::shrink("pedidos.parquet", "menor.parquet", &reparquet::Options::default())?;
println!("{} -> {} bytes", report.bytes_before, report.bytes_after);
```

## O que ele garante

- **As mesmas linhas.** O arquivo novo é lido de volta e comparado, linha por linha, antes de receber o nome final.
- **Nunca maior.** Se nada ajudar, a saída é uma cópia do original.
- **O original não é alterado**, e a mesma entrada dá sempre a mesma saída.
- As colunas, os tipos e as anotações do arquivo são mantidos.

## Limites

- Leva tempo: de um segundo numa tabela pequena a cerca de três minutos em um milhão de linhas com 105 colunas. Serve para
  arquivos gravados uma vez e lidos muitas.
- Mantém cerca de 128 milhões de valores na memória por vez. Tabelas maiores são ordenadas em pedaços, o que pode
  economizar menos.
- O compressor é sempre o Zstandard. Filtros de Bloom e a informação de ordenação do arquivo original não são levados.
- A ordem também pode ajudar ou atrapalhar filtros. Se suas consultas dependem de linhas ordenadas por uma coluna, como uma
  data, mantenha a ordem.

## Como funciona

1. Cada valor é trocado pela sua posição em ordem, para comparar linhas depressa.
2. Várias ordens são montadas: algumas colunas principais, escolhidas uma por vez, e uma caminhada que vai sempre para a
   linha mais parecida entre 24 listas ordenadas, a heurística "multiple lists" de
   [Lemire, Kaser e Gutarra (2012)](https://arxiv.org/abs/1207.2189).
3. Cada ordem é gravada de verdade, com todas as codificações de cada coluna, e medida. O que se aprende sobre o custo de
   cada coluna melhora as ordens seguintes.
4. As três melhores são medidas de novo no nível final, e a menor é gravada.

Outras ferramentas: o [parquet-linter](https://github.com/XiangpengHao/parquet-linter) escolhe codificações e compressores
para ler mais rápido e não muda a ordem. O V-Order, da Microsoft, também reordena linhas, dentro dos produtos dela. Nenhum
dos dois foi medido aqui.

## Licença

MIT
