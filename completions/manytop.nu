# Load with: source manytop.nu
# Keep existing external completers intact. The module also supports
# "use manytop.nu *" when the file is named after the command.
module manytop-completions {
    def candidates [place: record] {
        let previous = ($place.command | skip 1 | drop 1)
        let current = ($place.command | last)
        let rows = (^manytop --complete ...$previous $"--current=($current)" | lines)
        let first = ($rows | get -o 0)
        if $first == '@files' {
            return null
        }
        if $first == "@files\t--file=" {
            let path = ($current | str substring 7..)
            # Let Nushell quote the filename before restoring the flag.
            let matches = ($path | commandline complete --type path)
            return {
                options: {filter: false}
                completions: ($matches | each {|file| $"--file=($file)" })
            }
        }
        $rows | each {|row|
            let pair = ($row | split row "\t")
            {value: $pair.0, description: ($pair | get -o 1 | default '')}
        }
    }

    @complete candidates
    export extern manytop [...args: string]
    @complete candidates
    export extern manytop.exe [...args: string]
}
export use manytop-completions *
