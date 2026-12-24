// @category DNF.Research
import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.Function;

public class NoirperaFindEntries extends GhidraScript {
    /** 只读查找包含已知指令的真实函数入口，不把内部标签另建为函数。 */
    @Override public void run() throws Exception {
        if (!"93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a".equals(currentProgram.getExecutableSHA256())) throw new IllegalStateException("原 EXE 摘要不符");
        for (String address : getScriptArgs()) {
            if (address.startsWith("refs:")) {
                var references = currentProgram.getReferenceManager().getReferencesTo(toAddr(address.substring(5)));
                while (references.hasNext()) {
                    var reference = references.next();
                    Function caller = getFunctionContaining(reference.getFromAddress());
                    println(address + " <- " + reference.getFromAddress() + " " + reference.getReferenceType()
                        + " caller=" + (caller == null ? "unknown" : caller.getEntryPoint()));
                }
                continue;
            }
            Function function = getFunctionContaining(toAddr(address));
            println(address + " -> " + (function == null ? "unknown" : function.getEntryPoint()+" "+function.getBody()));
        }
    }
}
