// 固定原 EXE 的局部分析；不运行全映像分析，不修改输入文件。
// @category DNF.Research
import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.DecompInterface;
import ghidra.app.decompiler.DecompileResults;
import ghidra.program.model.address.Address;
import ghidra.program.model.address.AddressSet;
import ghidra.program.model.listing.Function;
import ghidra.program.model.listing.Instruction;
import ghidra.program.model.listing.FlowOverride;
import ghidra.program.model.symbol.SourceType;
import java.nio.file.*;
import java.nio.charset.StandardCharsets;
import java.util.*;

public class NoirperaDecompile extends GhidraScript {
    /** 按明确入口建立函数与直接调用边界，保留失败项，不将反编译视作原源码。 */
    @Override public void run() throws Exception {
        if (!"93280600129a94780ed5b186aa5133d355c7148924ca1e48927096dc1fa69e3a".equals(currentProgram.getExecutableSHA256())) throw new IllegalStateException("原 EXE 摘要不符");
        String[] args = getScriptArgs();
        Path out = Paths.get(args[1]);
        Files.createDirectories(out);
        LinkedHashSet<Address> seeds = new LinkedHashSet<>();
        for (String row : Files.readAllLines(Paths.get(args[0]))) {
            if (!row.isBlank()) seeds.add(toAddr(row.trim()));
        }
        ArrayList<Address> work = new ArrayList<>(seeds);
        // 虚表入口也参与函数边界划分，防止尾调用把公共基类的整个更新器并入派生方法。
        if (args.length > 2) {
            for (String row : Files.readAllLines(Paths.get(args[2]))) {
                if (!row.isBlank() && !work.contains(toAddr(row.trim()))) work.add(toAddr(row.trim()));
            }
        }
        for (int i = 0; i < work.size(); i++) {
            Address a = work.get(i);
            if (getFunctionAt(a) == null) { disassemble(a); createFunction(a, null); }
            Function f = getFunctionAt(a);
            if (f == null || !seeds.contains(a)) continue;
            for (Instruction ins : currentProgram.getListing().getInstructions(f.getBody(), true)) {
                if (!ins.getFlowType().isCall()) continue;
                for (Address dest : ins.getFlows()) {
                    if (currentProgram.getMemory().contains(dest) && !work.contains(dest)) work.add(dest);
                }
            }
        }
        // 用显式入口隔开尾调用，避免未做全局分析时把相邻方法并入同一函数。
        HashSet<Address> entries = new HashSet<>(work);
        ArrayList<Function> old = new ArrayList<>();
        for (Function f : currentProgram.getFunctionManager().getFunctions(true)) old.add(f);
        for (Function f : old) entries.add(f.getEntryPoint());
        TreeSet<Address> ordered = new TreeSet<>(entries);
        for (Function f : old) currentProgram.getFunctionManager().removeFunction(f.getEntryPoint());
        for (Address a : entries) {
            AddressSet body = new AddressSet();
            ArrayDeque<Address> queue = new ArrayDeque<>();
            queue.add(a);
            while (!queue.isEmpty()) {
                Address pc = queue.remove();
                Address upper = ordered.higher(a);
                if (pc.compareTo(a) < 0 || (upper != null && pc.compareTo(upper) >= 0)) continue;
                if (body.contains(pc) || (!pc.equals(a) && entries.contains(pc))) continue;
                Instruction ins = getInstructionAt(pc);
                if (ins == null) { disassemble(pc); ins = getInstructionAt(pc); }
                if (ins == null) continue;
                body.addRange(ins.getMinAddress(), ins.getMaxAddress());
                if (!ins.getFlowType().isCall()) {
                    for (Address dest : ins.getFlows()) {
                        if (currentProgram.getMemory().contains(dest)) queue.add(dest);
                    }
                }
                Address fall = ins.getFallThrough();
                if (fall != null) queue.add(fall);
            }
            if (!body.isEmpty()) {
                try { currentProgram.getFunctionManager().createFunction(null, a, body, SourceType.ANALYSIS); }
                catch (Exception ex) { println("boundary unavailable " + a + " " + ex.getMessage()); }
            }
        }
        // 指向另一已知函数入口的无条件尾跳按调用后返回标记，避免反编译器跨入公共更新器。
        for (Address a : entries) {
            Function f = getFunctionAt(a);
            if (f == null) continue;
            for (Instruction ins : currentProgram.getListing().getInstructions(f.getBody(), true)) {
                if (!ins.getFlowType().isJump() || ins.getFlowType().isConditional()) continue;
                Address[] flows = ins.getFlows();
                if (flows.length == 1 && entries.contains(flows[0]) && !f.getBody().contains(flows[0])) {
                    ins.setFlowOverride(FlowOverride.CALL_RETURN);
                }
            }
        }
        DecompInterface engine = new DecompInterface();
        engine.openProgram(currentProgram);
        for (Address a : seeds) {
            if (monitor.isCancelled()) break;
            Function f = getFunctionAt(a);
            String body = "unavailable";
            if (f != null) {
                DecompileResults result = engine.decompileFunction(f, 45, monitor);
                body = result.decompileCompleted() ? result.getDecompiledFunction().getC() : result.getErrorMessage();
            }
            Files.writeString(out.resolve(a.toString() + ".c"), body, StandardCharsets.UTF_8);
            println("exported " + a);
        }
        engine.dispose();
    }
}
