(* Checks the NFC implementation against every line of unicode/nfc_tests.txt.

     dune build --root ocaml && ocaml/_build/default/test/nfc_test.exe unicode/nfc_tests.txt *)

let () =
  let path = if Array.length Sys.argv > 1 then Sys.argv.(1) else "unicode/nfc_tests.txt" in
  let lines = In_channel.with_open_bin path In_channel.input_lines in
  let bad = ref 0 and total = ref 0 in
  List.iter
    (fun line ->
      match String.split_on_char ' ' (String.trim line) with
      | ("NFC" | "NOT" as want) :: cps ->
        incr total;
        let cps = Array.of_list (List.map (fun h -> int_of_string ("0x" ^ h)) (List.filter (( <> ) "") cps)) in
        let got = if Nfc.is_nfc cps then "NFC" else "NOT" in
        if got <> want then begin
          incr bad;
          Printf.printf "wrong: %s (got %s)\n" line got
        end
      | _ -> ())
    lines;
  Printf.printf "%d/%d NFC tests pass\n" (!total - !bad) !total;
  exit (if !bad = 0 then 0 else 1)
