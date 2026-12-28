# Sourced by the tests: starts CUPS with two printers, "Office" and "Other", that write
# PDF files to $printed. Needs the rights of an administrator, as in the images.
printed=/root/PDF
start_printers() {
    # CUPS would prepare for as many files as it may open, and give up.
    (ulimit -n 4096 && cupsd)
    for _ in $(seq 50); do
        lpstat -r 2> /dev/null | grep -q "is running" && break
        sleep 0.1
    done
    local model name
    model=$(lpinfo -m 2> /dev/null | grep -m1 -o '^[^ ]*CUPS-PDF_noopt.ppd')
    for name in Office Other; do
        lpadmin -p $name -E -v cups-pdf:/ -m "$model" 2> /dev/null
    done
    lpadmin -d Office
}
# The file for a job, which is named like it with something added: job NAME
job() { ls "$printed/$1"*.pdf 2> /dev/null | head -1; }
pages_are() { [ "$(pdfinfo "$(job "$1")" 2> /dev/null | sed -n 's/^Pages: *//p')" = "$2" ]; }
# A picture of a printed page with a pixel for each millimetre: page_of NAME NUMBER OUT
page_of() { pdftoppm -r 25.4 -f "$2" -l "$2" -png -singlefile "$(job "$1")" "${3%.png}"; }
# Printers do not keep colors exactly: pixel_like FILE X Y RRGGBB
pixel_like() {
    local r g b
    read -r r g b < <(convert "$1" -format "%[fx:round(255*p{$2,$3}.r)] %[fx:round(255*p{$2,$3}.g)] %[fx:round(255*p{$2,$3}.b)]" info:)
    near() { [ $(($1 - 0x$2)) -le 12 ] && [ $((0x$2 - $1)) -le 12 ]; }
    near "$r" "${4:0:2}" && near "$g" "${4:2:2}" && near "$b" "${4:4:2}"
}
