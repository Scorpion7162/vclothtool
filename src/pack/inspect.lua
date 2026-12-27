-- Run vcloth_<resource> in F8 while wearing the corresponding freemode ped.
RegisterCommand('vcloth_' .. GetCurrentResourceName(), function()
    local ped = PlayerPedId()
    local model = GetEntityModel(ped)
    local checked, failed = 0, 0
    for _, entry in ipairs(entries) do
        local name, collection, slot, id, index, expected = table.unpack(entry)
        if model == GetHashKey(name) then
            local prop = slot:sub(1, 2) == 'p_'
            local drawables = prop and GetNumberOfPedCollectionPropDrawableVariations or GetNumberOfPedCollectionDrawableVariations
            local textures = prop and GetNumberOfPedCollectionPropTextureVariations or GetNumberOfPedCollectionTextureVariations
            local actual = index < drawables(ped, id, collection) and textures(ped, id, collection, index) or -1
            checked = checked + 1
            if actual ~= expected then
                failed = failed + 1
                print(('%s %s #%d expected %d textures, got %d (-1 means missing)'):format(collection, slot, index, expected, actual))
            end
        end
    end
    print(('Checked %d slots on current ped, %d mismatches'):format(checked, failed))
end, false)
