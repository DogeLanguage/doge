# Doge Tutorial

A first path through Doge, from installing it to a small tested program. Each step builds on the
last and shows what the code prints; type the code in yourself and run it. For a quick recipe see
[HOWTO.md](HOWTO.md); for every rule of a form see [SYNTAX.md](SYNTAX.md).

The program is a roster for a dog shelter: it lists the dogs, finds one by name, and works out its
adoption fee.

## 1. Install doge

Download a prebuilt `doge` for your platform, or build it with cargo, as
[PACKAGING.md](PACKAGING.md#installing-the-compiler) describes. Doge turns your script into a native
program with the Rust toolchain, so install Rust too ([rustup.rs](https://rustup.rs)). Then check
that the shell finds it:

```sh
doge --version
```

## 2. Make a project

```sh
doge new shelter
cd shelter
doge bark
```

```text
much hello from shelter. very wow.
```

`doge new` wrote a small project: `doge.toml` (the manifest: the package name, its entry file, its
dependencies), `main.doge` (the program), a sample module `greeting.doge` with its test
`test_greeting.doge`, a `README.md`, and a `.gitignore`. `doge bark` compiles the entry file to a
native binary and runs it. The first run waits for the Rust compiler; after that, an unchanged
program starts at once.

You will write your own module and test below, so delete the two sample files:

```sh
rm greeting.doge test_greeting.doge
```

## 3. Say something

Replace `main.doge` with:

```doge
such shelter = "Much Wow Shelter"
such waiting = 3

bark "welcome to {shelter}"
bark "{waiting} dogs are waiting for a home"
waiting = waiting - 1
bark "now {waiting}"

wow
```

```text
welcome to Much Wow Shelter
3 dogs are waiting for a home
now 2
```

Every script follows the same few rules:

- `such` declares a new name. Plain `=` changes a name that already exists; assigning a name that
  was never declared is a compile error, so a typo cannot quietly make a new variable.
- `bark` prints one value. A `{...}` hole inside a string puts the value of any expression there.
- The script ends with `wow` on a line of its own. Forget it and doge stops with
  `very incomplete. such missing wow.`, pointing at the end of the file.

Run `doge check` to find mistakes without building anything: it reports every compile error and
warning, and prints nothing when the script is clean.

## 4. Functions

```doge
such adoption_fee much age, discount = 0:
    such base = 50 if age >= 10 else 120
    return base - discount
wow

bark adoption_fee(4)
bark adoption_fee(12)
bark adoption_fee(4, discount = 20)

wow
```

```text
120
50
100
```

`such name much params:` defines a function, and its body ends with a `wow` lined up under the
`such`. A parameter may have a default, which must be a literal, and any argument may be passed by
its name, like `discount = 20`. `a if cond else b` picks between two values. A function without
parameters leaves out `much`: `such greet:`. More in [SYNTAX.md](SYNTAX.md#6-functions).

## 5. Collections

```doge
such names = ["kabosu", "cheems", "walter"]
such ages = {"kabosu": 18, "cheems": 4, "walter": 1}

names.append("balto")
ages["balto"] = 11

for name in names:
    if ages[name] >= 10:
        bark "{name} is {ages[name]}: very senior"
    elif ages[name] < 2:
        bark "{name} is {ages[name]}: such pup"
    else:
        bark "{name} is {ages[name]}"

such breeds = {"shiba", "bull terrier", "shiba"}
bark breeds
bark "{len(names)} dogs, {len(breeds)} breeds"
bark "rex" in ages

wow
```

```text
kabosu is 18: very senior
cheems is 4
walter is 1: such pup
balto is 11: very senior
{"shiba", "bull terrier"}
4 dogs, 2 breeds
false
```

A List `[...]` keeps its order, a Dict `{key: value}` maps keys to values (in the order you added
them), and a Set `{a, b}` holds each value once. Values have methods: `names.append`,
`ages.keys()`, `"kabosu".upper()`. `if`, `elif`, `else`, `for`, and `while` blocks end where the
indentation goes back, with no `wow`. Every method is listed in
[STDLIB.md](STDLIB.md#collection-methods-no-import-needed).

## 6. Comprehensions and lambdas

```doge
such ages = {"kabosu": 18, "cheems": 4, "walter": 1, "balto": 11}

such seniors = [name for name, age in ages.items() if age >= 10]
bark seniors

such fees = {name: 50 if age >= 10 else 120 for name, age in ages.items()}
bark fees

such youngest_first = sorted(ages.keys(), key = much name: ages[name])
bark youngest_first

such double = much x: x * 2
bark double(fees["cheems"])

wow
```

```text
["kabosu", "balto"]
{"kabosu": 50, "cheems": 120, "walter": 120, "balto": 50}
["walter", "cheems", "balto", "kabosu"]
240
```

A comprehension builds a List, Dict, or Set from a loop in one expression, with an optional `if` to
filter. `much x: x * 2` is a lambda: a small function value whose body is one expression. Here one
tells `sorted` what to compare. See [SYNTAX.md](SYNTAX.md#51-comprehensions) and
[lambdas](SYNTAX.md#lambdas-much-functions-as-values).

## 7. Objects

```doge
many Dog:
    such init much name, age, breed = "mixed":
        self.name = name
        self.age = age
        self.breed = breed
    wow

    such is_senior:
        return self.age >= 10
    wow

    such show:
        return "{self.name} ({self.breed}, {self.age})"
    wow
wow

such kabosu = Dog("kabosu", 18, "shiba")
bark kabosu
bark kabosu.is_senior()
bark [Dog("walter", 1), Dog("balto", 11)]

wow
```

```text
kabosu (shiba, 18)
true
[walter (mixed, 1), balto (mixed, 11)]
```

`many Dog:` defines a class, closed by its own `wow`. Calling `Dog(...)` makes an object and runs
its `init` method, where `self` is the new object and assigning `self.name` gives it a field. A
method named `show` decides how the object prints. A class may inherit another with
`many Shibe much Dog:`; see [SYNTAX.md](SYNTAX.md#8-objects).

## 8. Errors

```doge
many NoSuchDog much Error:
    such init much name:
        super.init("no dog named {name} lives here")
        self.name = name
    wow
wow

such ages = {"kabosu": 18, "walter": 1}

such age_of much name:
    if name not in ages:
        bonk NoSuchDog(name)
    return ages[name]
wow

for name in ["walter", "rex"]:
    pls
        bark "{name} is {age_of(name)}"
    oh no err!
        bark "{err.type}: {err}"
    anyway
        bark "checked {name}"

pls
    bark int("twelve")
oh no err!
    bark isa(err, ValueError)
    bark err.message

wow
```

```text
walter is 1
checked walter
NoSuchDog: no dog named rex lives here
checked rex
true
cannot turn "twelve" into an Int
```

An error is an object. Your own kind of error is a class that inherits `Error`, and
`super.init(message)` sets its message. `bonk` raises it. `pls` runs a block, and if anything in it
raises, `oh no err!` catches the error as `err`; `anyway` runs afterwards on every path, whether the
block failed or not. The errors doge raises itself are classes too (`ValueError`, `KeyError`, ...),
so `isa(err, ValueError)` tells them apart.

An error nobody catches stops the program with a report on stderr: what went wrong, where, and the
calls that led there. Try `bark age_of("rex")` outside the `pls`. The report styles are in
[ERRORS.md](ERRORS.md), and [SYNTAX.md](SYNTAX.md#7-error-handling) has the details.

## 9. Modules

Time to put the pieces together. Code you want to share between files goes in a module: a `.doge`
file that holds only definitions. Create `dogs.doge`:

```doge
# The shelter's dogs, and the error for one that is not here.

many NoSuchDog much Error:
    such init much name:
        super.init("no dog named {name} lives here")
        self.name = name
    wow
wow

many Dog:
    such init much name, age, breed = "mixed":
        self.name = name
        self.age = age
        self.breed = breed
    wow

    such is_senior:
        return self.age >= 10
    wow

    such show:
        return "{self.name} ({self.breed}, {self.age})"
    wow
wow

such find much roster, name:
    for dog in roster:
        if dog.name == name:
            return dog
    bonk NoSuchDog(name)
wow

such fee much dog, discount = 0:
    such base = 50 if dog.is_senior() else 120
    return base - discount
wow

wow
```

Then replace `main.doge` with a program that imports it:

```doge fragment
so dogs

such roster = [
    dogs.Dog("kabosu", 18, "shiba"),
    dogs.Dog("cheems", 4, "shiba"),
    dogs.Dog("walter", 1, "bull terrier"),
    dogs.Dog("balto", 11),
]

bark "{len(roster)} dogs live here:"
for dog in sorted(roster, key = much d: d.age):
    bark "  {dog}"

such seniors = [dog.name for dog in roster if dog.is_senior()]
such breeds = {dog.breed for dog in roster}
bark "seniors: {seniors}"
bark "breeds: {len(breeds)}"

for name in ["walter", "rex"]:
    pls
        such found = dogs.find(roster, name)
        bark "{found.name} costs {dogs.fee(found, discount = 20)}"
    oh no err!
        bark "sorry: {err}"
    anyway
        bark "next, please"

wow
```

```sh
doge bark
```

```text
4 dogs live here:
  walter (bull terrier, 1)
  cheems (shiba, 4)
  balto (mixed, 11)
  kabosu (shiba, 18)
seniors: ["kabosu", "balto"]
breeds: 3
walter costs 100
next, please
sorry: no dog named rex lives here
next, please
```

`so dogs` loads `dogs.doge` from the same directory and binds its definitions under `dogs.`, so
`dogs.Dog`, `dogs.find`, and `dogs.NoSuchDog` all work. The same `so` imports a built-in module
such as `so json` or `so nerd` ([STDLIB.md](STDLIB.md#modules)), or a dependency another project
provides ([PACKAGING.md](PACKAGING.md#dependencies)). A module runs no code of its own when
imported, which is why it may only hold definitions.

## 10. Test it

A test file is named `test_*.doge`, and each of its functions named `test...` is one test. `amaze`
checks that something holds. Create `test_dogs.doge`:

```doge fragment
so dogs

such test_seniors_are_ten_or_older:
    amaze dogs.Dog("balto", 10).is_senior()
    amaze not dogs.Dog("walter", 1).is_senior()
wow

such test_find_raises_for_a_stranger:
    pls
        dogs.find([], "rex")
        amaze false, "find should have raised"
    oh no err!
        amaze isa(err, dogs.NoSuchDog), err.message
wow

wow
```

```sh
doge test
```

```text
such test: test_dogs.doge
  ✓ test_seniors_are_ten_or_older
  ✓ test_find_raises_for_a_stranger

much wow. very pass. 2 passed.
```

In a pipe or a CI log the marks read `ok` and `FAILED` instead. A falsy `amaze` fails its
test, and the report points at that line with the `amaze`'s message. `doge test --filter find`
runs only the tests whose name contains `find`. Tests run on doge's interpreter, so there is no
build to wait for. Every option is in [CLI.md](CLI.md#testing).

## 11. Format it

`doge fmt` rewrites every `.doge` file in the project to the one canonical style: four-space
indents, a space around `=` and binary operators, a space after each comma. Say `dogs.doge` held
this:

```doge fragment
such fee much dog,discount=0:
  such base=50 if dog.is_senior() else 120
  return base-discount
wow
```

`doge fmt --diff` shows what would change, and `doge fmt` changes it:

```text
-such fee much dog,discount=0:
-  such base=50 if dog.is_senior() else 120
-  return base-discount
+such fee much dog, discount = 0:
+    such base = 50 if dog.is_senior() else 120
+    return base - discount
```

In CI, `doge fmt --check` fails when a file is not formatted. Editors format through the language
server ([CLI.md](CLI.md#formatting)).

## 12. Build it

```sh
doge build
./shelter
```

`doge build` writes the native binary `./shelter` (named after the package): a single file that
runs without doge or Rust installed. Give it `--target` to build for another platform
([HOWTO.md](HOWTO.md#build-a-binary-for-another-platform)).

## Where next

- [`examples/tour.doge`](../examples/tour.doge): the whole language in one commented file.
- [HOWTO.md](HOWTO.md): recipes for files, JSON, HTTP, subprocesses, and more.
- [SYNTAX.md](SYNTAX.md) and [STDLIB.md](STDLIB.md): the reference for every form, builtin, and
  module.
- [CLI.md](CLI.md): every command and option; [PACKAGING.md](PACKAGING.md): projects and
  dependencies.
