// @category DNF.Research
import ghidra.app.script.GhidraScript;
public class NoirperaRemoveLabels extends GhidraScript {
    /** 移除已由有界原指令否定的假入口，只更正分析元数据，不修改固定映像字节。 */
    @Override public void run() throws Exception {
        if (!"93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a".equals(currentProgram.getExecutableSHA256())) throw new IllegalStateException("原 EXE 摘要不符");
        for (String address : getScriptArgs()) {
            if (getFunctionAt(toAddr(address)) != null) currentProgram.getFunctionManager().removeFunction(toAddr(address));
            println("Removed non-entry " + address);
        }
    }
}
