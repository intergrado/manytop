# Install as manytop.elv alongside rc.elv, then add "use ./manytop" to rc.elv.
use str

var manytop-complete = {|@words|
    var previous = $words[1..-1]
    var current = $words[-1]
    e:manytop --complete $@previous "--current="$current | from-lines | each {|line|
        var pair = [(str:split "\t" $line)]
        if (eq $pair[0] '@files') {
            if (== (count $pair) 1) {
                edit:complete-filename $current
            } else {
                # Keep the native directory suffix, quoting and display style.
                var path = (str:trim-prefix $current $pair[1])
                edit:complete-filename $path | each {|item|
                    edit:complex-candidate $pair[1]$item[stem] &code-suffix=$item[code-suffix] &display=$item[display]
                }
            }
        } elif (== (count $pair) 2) {
            edit:complex-candidate $pair[0] &display=$pair[0]'  '$pair[1]
        } else {
            put $pair[0]
        }
    }
}

set edit:completion:arg-completer[manytop] = $manytop-complete
set edit:completion:arg-completer[manytop.exe] = $manytop-complete
