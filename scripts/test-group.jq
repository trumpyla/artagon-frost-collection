# Join catalog test declarations to Cargo workspace targets by source path.
def selected:
  ($id == "" or .id == $id)
  and ($tag == "" or (.tags | index($tag)) != null)
  and ($kind == "" or .kind == $kind)
  and ($area == "" or .area == $area)
  and ($cost == "" or .cost == $cost);

$metadata[0] as $workspace
| INDEX(
    $workspace.packages[] as $pkg | $pkg.targets[] |
    {path: (.src_path | ltrimstr($workspace.workspace_root + "/")),
     package: $pkg.name, binary: .name, kind: .kind[0]};
    .path
  ) as $targets
| [inputs as $catalog
   | (input_filename | sub("verification/metadata/catalog.json$"; "")) as $base
   | [$catalog.isolated[]? | sub("Cargo.toml$"; "")] as $isolated
   | $catalog.cases[] | select(selected)
   | . as $case
   | if any($isolated[]; . as $dir | $case.target | startswith($dir)) then
       {skip: "isolated package"}
     elif (.selector | startswith("test:") | not) then
       {skip: "structural selector"}
     else
       ($targets[$base + .target] // error("unknown workspace target for " + .id)) as $target
       | if (["lib", "test", "bin", "example"] | index($target.kind)) == null then
           {skip: "other target kind"}
         else
           $target + {id: .id, test: (.selector | ltrimstr("test:"))}
         end
     end]
