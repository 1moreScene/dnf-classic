// 固定原EXE已存在的真入口范围，仅导出，不重建函数边界。
// @category DNF.Research
import ghidra.app.script.GhidraScript;
import ghidra.program.model.address.Address;
import ghidra.program.model.listing.Function;
import java.nio.file.*;
import java.util.*;
public class NoirperaEntryRanges extends GhidraScript {
    /** 仅接受同版本真入口并保存原函数体包围区间，缺失项立即报错以免猜测末地址。 */
    @Override public void run() throws Exception {
        if (!"93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a".equals(currentProgram.getExecutableSHA256())) throw new IllegalStateException("原EXE摘要不符");
        String[] args=getScriptArgs();ArrayList<String> rows=new ArrayList<>();
        for(String line:Files.readAllLines(Paths.get(args[0]))) {
            if(line.isBlank())continue;
            Address entry=toAddr(line.trim());Function f=getFunctionAt(entry);
            if(f==null)throw new IllegalStateException("不存在真入口 "+entry);
            rows.add(String.format("\"%s\":{\"start\":\"%s\",\"end\":\"%s\"}",entry,entry,f.getBody().getMaxAddress().add(1)));
        }
        Files.writeString(Paths.get(args[1]),"{\n"+String.join(",\n",rows)+"\n}\n");
    }
}
